// Optical liquid shading pass (ADR-0029): exact unpolarized dielectric Fresnel, profile-tiered
// world reflections (`Sky`, `CoarseTrace`, `FullTrace`) with footprint-spread sun/moon glint,
// metric Beer-Lambert depth absorption, 4-corner chunk tints, single-scattered ambient
// in-scatter, and submerged Snell's window / total internal reflection / underwater fog.
// Runs between `gather` and `composite` only on worlds that hold a `LIQUID` material row.
//
// Bindings, group 2:
//   0  texture_2d<f32>   hit_pos_in      the hit pass's rgba32float position + t
//   1  texture_2d<u32>   hit_info_in     the hit pass's rgba16uint normal, material, flags
//   2  storage, read     liquid_rec_in   per-pixel liquid record (`array<vec4<u32>>`, 16 B/px)
//   3  texture_2d<f32>   irradiance_in   the filtered (or unfiltered) irradiance at each hit
//   4  texture_2d<f32>   direct_acc_in   the temporal pass's accumulated direct part
//   5  texture_2d<f32>   vis_in          this frame's visibility samples
//   6  texture_2d<f32>   pair_in         this frame's visibility pair
//   7  texture_2d<f32>   indirect_in     the probe gather's indirect irradiance
//   8  uniform           sky_e           `E_sky` per direction
//   9  storage texture   liquid_add_out  rgba16float: pre-exposed reflected + in-scatter rgb
//  10  storage texture   liquid_mul_out  rgba16float: `(1 - F) * T` rgb, surface `t` in a
//                                        (`-1.0` on dry pixels, `0.0` when submerged)
//  11  texture_2d<u32>   water_tints     wrapped 4-corner chunk water tints
//                                        (`Rgba32Uint`, 16 B/column: c00, c10, c01, c11)
//  12  storage, read     liquid_store    the light store (`bake::Store`), read by traced
//                                        reflections (`CoarseTrace` / `FullTrace`)
//  13  texture_2d_array<u32> level_materials clip levels' top opaque material ids (`R16Uint`,
//                                        `(W*32)x(W*32)x5`, matching `level_columns`)
//  14  texture_2d<f32>   cloud_bsm_in    512 x 512 world-snapped Beer Shadow Map (ADR-0030)
//  17  storage, read     night_data      night sky catalogue and bodies (night.wgsl, ADR-0032)

@group(1) @binding(2) var cloud_sky_in: texture_2d<f32>;

@group(2) @binding(0) var hit_pos_in: texture_2d<f32>;
@group(2) @binding(1) var hit_info_in: texture_2d<u32>;
@group(2) @binding(2) var<storage, read> liquid_rec_in: array<vec4<u32>>;
@group(2) @binding(3) var irradiance_in: texture_2d<f32>;
@group(2) @binding(4) var direct_acc_in: texture_2d<f32>;
@group(2) @binding(5) var vis_in: texture_2d<f32>;
@group(2) @binding(6) var pair_in: texture_2d<f32>;
@group(2) @binding(7) var indirect_in: texture_2d<f32>;
@group(2) @binding(8) var<uniform> sky_e: array<vec4<f32>, 6>;
@group(2) @binding(9) var liquid_add_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(10) var liquid_mul_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(11) var water_tints: texture_2d<u32>;
@group(2) @binding(12) var<storage, read> liquid_store: array<u32>;
@group(2) @binding(13) var level_materials: texture_2d_array<u32>;
@group(2) @binding(14) var cloud_bsm_in: texture_2d<f32>;

const LIQ_COARSE_ESCALATE_T: f32 = 64.0;
const LIQ_SHADOW_ESCALATE_T: f32 = 32.0;
const FAR_BED_MAX_M: f32 = 48.0;

// Bilinearly samples the wrapped 4-corner chunk water tint (`[r, g, b, clarity]` in `[0, 1]`)
// at world voxel XY `p_xy` inside the centered `water_tints` table (covering up to `256 x 256`
// chunk columns = 1.64 km across the far-field clipmap), clamping smoothly to the outer border
// past `+-819 m` so pelagic oceans and distant rivers carry their outer tint seamlessly into
// `L4..L5` and `far_skirt.wgsl` without a square tint cutoff.
fn sample_water_tint(p_xy: vec2<f32>) -> vec4<f32> {
    let g = p_xy / 64.0;
    let dims = vec2<i32>(textureDimensions(water_tints));
    if (any(dims <= vec2<i32>(0))) {
        return vec4<f32>(1.0);
    }
    let tmin = params.window_min.xy + (params.window_size.xy / 2) - (dims / 2);
    let tmax = tmin + dims - vec2<i32>(1);
    let gc = clamp(g, vec2<f32>(tmin), vec2<f32>(tmax) + vec2<f32>(0.9999));
    let c = clamp(vec2<i32>(floor(gc)), tmin, tmax);
    let wr = ((c % dims) + dims) % dims;
    let packed = textureLoad(water_tints, wr, 0);
    let c00 = unpack4x8unorm(packed.x);
    let c10 = unpack4x8unorm(packed.y);
    let c01 = unpack4x8unorm(packed.z);
    let c11 = unpack4x8unorm(packed.w);
    let f = clamp(gc - vec2<f32>(c), vec2<f32>(0.0), vec2<f32>(1.0));
    return mix(mix(c00, c10, f.x), mix(c01, c11, f.x), f.y);
}

// Exact unpolarized dielectric Fresnel reflectance from medium `eta_i` into `eta_t` at
// incident cosine `cos_i_in` (returns 1.0 under total internal reflection).
fn liquid_fresnel(cos_i_in: f32, eta_i: f32, eta_t: f32) -> f32 {
    let cos_i = clamp(cos_i_in, 0.0, 1.0);
    let sin2_i = max(1.0 - cos_i * cos_i, 0.0);
    let eta = eta_i / max(eta_t, 1e-4);
    let sin2_t = eta * eta * sin2_i;
    if (sin2_t >= 1.0) {
        return 1.0;
    }
    let cos_t = sqrt(max(1.0 - sin2_t, 0.0));
    let r_par = (eta_t * cos_i - eta_i * cos_t) / max(eta_t * cos_i + eta_i * cos_t, 1e-7);
    let r_perp = (eta_i * cos_i - eta_t * cos_t) / max(eta_i * cos_i + eta_t * cos_t, 1e-7);
    return clamp(0.5 * (r_par * r_par + r_perp * r_perp), 0.0, 1.0);
}

// Pre-exposed filtered irradiance at pixel `q` (same assembly as `composite.wgsl`).
fn liquid_floor_irradiance(q: vec2<i32>, rec: HitRecord, ex: f32) -> vec3<f32> {
    let v = textureLoad(irradiance_in, q, 0);
    var e = v.xyz;
    if ((params.lighting & LIGHTING_FILTER_OFF) != 0u || v.w < 0.0) {
        e += textureLoad(direct_acc_in, q, 0).xyz;
        e += sky_pair_term_for(sky_e, textureLoad(pair_in, q, 0).x, textureLoad(vis_in, q, 0).a, rec.n, rec.entity)
            * light_ramp_far(rec);
    }
    if ((params.lighting & LIGHTING_INDIRECT) != 0u) {
        e += textureLoad(indirect_in, q, 0).xyz * ex;
    }
    return max(e, vec3<f32>(0.0));
}

// Energy-conserving footprint-spread reflection of one celestial disc (`l`, `e`, `radius`) on a
// wave surface: matches `disc_of` when `wave_scale == 0`, and widens into a smooth normalized
// Gaussian lobe of angular width `sigma` when waves are present to prevent 1-px sparkle under
// FSR 2 (ADR-0029).
fn liquid_body_glint(
    r_dir: vec3<f32>,
    l: vec3<f32>,
    e: vec3<f32>,
    radius: f32,
    alt_m: f32,
    pix: f32,
    sigma_wave: f32,
) -> vec3<f32> {
    if (all(e <= vec3<f32>(0.0)) || dot(r_dir, l) <= 0.0 || l.z <= -0.02) {
        return vec3<f32>(0.0);
    }
    if (sigma_wave <= 1e-4) {
        return disc_of(r_dir, l, e, radius, alt_m, pix);
    }
    let sigma = max(radius, max(pix, sigma_wave));
    let a = asin(min(length(cross(r_dir, l)), 1.0));
    let u = a / sigma;
    if (u >= 4.5) {
        return vec3<f32>(0.0);
    }
    let norm = 1.0 / max(2.0 * PI * sigma * sigma, 1e-10);
    let horizon = smoothstep(-0.02, 0.04, l.z);
    return e * transmittance(alt_m, max(l.z, 0.0)) * (exp(-0.5 * u * u) * norm * horizon);
}

// Reflected sky radiance plus footprint-spread sun/moon glint and night sky along `r_dir`.
fn liquid_sky_and_glint(r_dir: vec3<f32>, m: u32, px: vec2<u32>) -> vec3<f32> {
    var out = vec3<f32>(0.0);
    let sigma_wave = 0.020 * min(liquid_wave_scale(m), 2.0);
    if (sky_on()) {
        out = sky_radiance(r_dir);
        if ((sky.flags & SKY_UNIFORM) == 0u) {
            let v = params.views[view_of(px)];
            let pix = (v.tan_up + v.tan_down) / max(f32(v.rect.w), 1.0);
            let alt_m = sky.camera_alt * 1000.0;
            out += liquid_body_glint(r_dir, sky.sun_dir, sky.sun_e, sky.sun_radius, alt_m, pix, sigma_wave);
            if (sigma_wave <= 1e-4 && night_on() && (night.flags & NIGHT_MOON_LIT) != 0u) {
                out += disc_of_lit(
                    r_dir,
                    sky.moon_dir,
                    sky.moon_e,
                    sky.moon_radius,
                    alt_m,
                    pix,
                    sky.sun_dir,
                    true,
                    night.moon_earthshine,
                    night.moon_maria,
                );
            } else {
                out += liquid_body_glint(r_dir, sky.moon_dir, sky.moon_e, sky.moon_radius, alt_m, pix, sigma_wave);
            }
        }
    }
    if (night_on()) {
        out += night_sky_reflected(r_dir, px, sigma_wave);
    }
    if (clouds_sky_lut_active() && r_dir.z > 0.0) {
        let cs = cloud_sky_sample(cloud_sky_in, r_dir);
        out = out * cs.a + cs.rgb;
    }
    return out;
}

// Single-cell baked emissive irradiance, sky visibility and chromatic sky tint read from
// `liquid_store` (`bake::Store`) for a reflection hit voxel `v` and face `face`, honouring
// `TABLE_FADING` (ADR-0108), `SKY_STALE`, and `TINT_WORD` (ADR-0131). Scalar right-shifts keep
// NVIDIA codegen safe.
struct LiquidStoreSample {
    emissive: vec3<f32>,
    sky_vis: f32,
    sky_tint: vec3<f32>,
    has_sky: bool,
};

fn liquid_store_from(block: u32, rec: u32, face: u32) -> vec3<f32> {
    let old = liquid_store[block + STORE_FADE_FROM];
    if (old != 0u) {
        return t9e5_unpack(liquid_store[rec - block + old + face]);
    }
    let chain = block + STORE_FADE_CHAIN;
    if (((liquid_store[chain + 6u] >> (16u + face)) & 1u) == 0u) {
        return vec3<f32>(0.0);
    }
    return t9e5_unpack(liquid_store[chain + face]);
}

fn liquid_store_sky_from(block: u32, rec: u32, face: u32, vis_fade: bool) -> vec2<f32> {
    if (!vis_fade) {
        return vec2<f32>(0.0);
    }
    let old_block = liquid_store[block + STORE_FADE_FROM];
    let old = select(block + STORE_FADE_CHAIN, rec - block + old_block, old_block != 0u);
    let a = liquid_store[old + VIS_WORD + 1u];
    let b = liquid_store[rec + VIS_WORD + 1u];
    if ((a & b & VIS_BAKED) == 0u || ((a | b) & SKY_STALE) != 0u) {
        return vec2<f32>(0.0);
    }
    let byte = (liquid_store[old + VIS_WORD + face / 4u] >> (8u * (face % 4u))) & 255u;
    return vec2<f32>(f32(byte) / 255.0, 1.0);
}

fn liquid_decode_tint(rec: u32, face: u32) -> vec3<f32> {
    let hi = liquid_store[rec + TINT_WORD + 1u];
    if ((hi & SKY_TINT_BAKED) == 0u) {
        return vec3<f32>(1.0);
    }
    let w = select(liquid_store[rec + TINT_WORD], hi, face >= 3u);
    let shift = 10u * (face % 3u);
    let p = (w >> shift) & 0x3FFu;
    return vec3<f32>(
        f32(p & 7u) / 7.0,
        f32((p >> 3u) & 15u) / 15.0,
        f32((p >> 7u) & 7u) / 7.0,
    );
}

fn liquid_store_tint_from(block: u32, rec: u32, face: u32, vis_fade: bool) -> vec4<f32> {
    if (!vis_fade) {
        return vec4<f32>(0.0);
    }
    let old_block = liquid_store[block + STORE_FADE_FROM];
    let old = select(block + STORE_FADE_CHAIN, rec - block + old_block, old_block != 0u);
    let a = liquid_store[old + VIS_WORD + 1u];
    let b = liquid_store[rec + VIS_WORD + 1u];
    if ((a & b & VIS_BAKED) == 0u || ((a | b) & SKY_STALE) != 0u) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(liquid_decode_tint(old, face), 1.0);
}

fn liquid_store_sample(v: vec3<i32>, face: u32, want_sky: bool) -> LiquidStoreSample {
    let shift = u32(params.store_origin.w);
    let per = 3u - shift;
    let c = vec3<i32>(v.x >> shift, v.y >> shift, v.z >> shift);
    let b = vec3<i32>(c.x >> per, c.y >> per, c.z >> per);
    let origin = params.store_origin.xyz;
    let size = params.store_size.xyz;
    let w = vec3<i32>(b.x >> 3u, b.y >> 3u, b.z >> 3u) - origin;
    if (any(w < vec3<i32>(0)) || any(w >= size)) {
        return LiquidStoreSample(vec3<f32>(0.0), 0.0, vec3<f32>(1.0), false);
    }
    let word = liquid_store[STORE_TABLE + u32(w.x + size.x * (w.y + size.y * w.z))];
    let block = word & TABLE_FIRST;
    if (block == 0u) {
        return LiquidStoreSample(vec3<f32>(0.0), 0.0, vec3<f32>(1.0), false);
    }
    let s = b & vec3<i32>(7);
    let dir = liquid_store[block + u32(s.x + 8 * (s.y + 8 * s.z))];
    if (dir == 0u) {
        return LiquidStoreSample(vec3<f32>(0.0), 0.0, vec3<f32>(1.0), false);
    }
    let n = 1 << per;
    let l = c & vec3<i32>(n - 1);
    let sub = u32(l.x + n * (l.y + n * l.z));
    let cells = u32(n * n * n);
    let rec = block + (dir >> 11u) - BRICK_WORDS * cells + BRICK_WORDS * sub;
    let tail = liquid_store[rec + 6u];
    if (((tail >> (16u + face)) & 1u) == 0u) {
        return LiquidStoreSample(vec3<f32>(0.0), 0.0, vec3<f32>(1.0), false);
    }
    var em = t9e5_unpack(liquid_store[rec + face]);
    let vis_w = liquid_store[rec + VIS_WORD + 1u];
    let has_sky = want_sky && (vis_w & VIS_BAKED) != 0u && (vis_w & SKY_STALE) == 0u;
    var sb = 0.0;
    var sky_tint = vec3<f32>(1.0);
    if (has_sky) {
        sb = f32((liquid_store[rec + VIS_WORD + face / 4u] >> (8u * (face % 4u))) & 255u) / 255.0;
        sky_tint = liquid_decode_tint(rec, face);
    }
    if ((word & TABLE_FADING) != 0u) {
        let fade_at = liquid_store[block + STORE_FADE_AT];
        let shape = liquid_store[block + STORE_FADE_SHAPE];
        let t = store_fade_weight(fade_at, shape);
        if (t < 1.0) {
            var was = liquid_store_from(block, rec, face);
            let old = liquid_store[block + STORE_FADE_FROM];
            var t2 = 1.0;
            if (old != 0u) {
                t2 = store_link_weight(
                    liquid_store[old + STORE_FADE_AT],
                    liquid_store[old + STORE_FADE_SHAPE],
                    fade_at,
                );
                if (t2 < 1.0) {
                    was = mix(liquid_store_from(old, rec - block + old, face), was, t2);
                }
            }
            em = mix(was, em, t);
            if (has_sky) {
                let vis_fade = (shape & STORE_FADE_VIS) != 0u;
                let was_sky = liquid_store_sky_from(block, rec, face, vis_fade);
                if (was_sky.y > 0.0) {
                    var sv = was_sky.x;
                    if (old != 0u && t2 < 1.0) {
                        let shape2 = liquid_store[old + STORE_FADE_SHAPE];
                        let was2 = liquid_store_sky_from(
                            old,
                            rec - block + old,
                            face,
                            (shape2 & STORE_FADE_VIS) != 0u,
                        );
                        if (was2.y > 0.0) {
                            sv = mix(was2.x, sv, t2);
                        }
                    }
                    sb = mix(sv, sb, t);
                }
                let was_tint = liquid_store_tint_from(block, rec, face, vis_fade);
                if (was_tint.w > 0.0) {
                    var tv = was_tint.xyz;
                    if (old != 0u && t2 < 1.0) {
                        let shape2 = liquid_store[old + STORE_FADE_SHAPE];
                        let was2 = liquid_store_tint_from(
                            old,
                            rec - block + old,
                            face,
                            (shape2 & STORE_FADE_VIS) != 0u,
                        );
                        if (was2.w > 0.0) {
                            tv = select(mix(was2.xyz, tv, t2), tv, all(was2.xyz == tv));
                        }
                    }
                    sky_tint = select(mix(tv, sky_tint, t), sky_tint, all(tv == sky_tint));
                }
            }
        }
    }
    return LiquidStoreSample(em * emission_scale[tail & 0xFFFFu], sb * sb, sky_tint, has_sky);
}

// Hit from walking a resident clip level `k` (`1..=3`) for a world reflection ray or key shadow.
struct LiquidClipHit {
    found: bool,
    t: f32,
    axis: i32,
    material: u32,
    level: u32,
};

// Top opaque material id at clip level `k` (`1..=5`) and clip-cell coordinate `v` from
// `level_materials` (`R16Uint`, `(W*32)x(W*32)x5`). Clip records store 1-unit opaque masks and
// sentinel `1` for all-opaque bricks (`upload_clip_record`), so material lookup reads the
// column material tiles instead of touching slot headers.
fn liquid_clip_level_material(k: u32, v: vec3<i32>) -> u32 {
    let w = far.window;
    if (w <= 0) {
        return 0u;
    }
    let dims = vec2<i32>(textureDimensions(level_materials));
    if (dims.x < w * COLUMN_CELLS || dims.y < w * COLUMN_CELLS) {
        return 0u;
    }
    let chunk = vec2<i32>(v.x >> 6u, v.y >> 6u);
    let rel = chunk - clip_min(k).xy;
    if (any(rel < vec2<i32>(0)) || any(rel >= vec2<i32>(w))) {
        return 0u;
    }
    let wr = wrap_rel2(rel, clip_min_mod(k).xy, vec2<i32>(w));
    let lc = v.xy - chunk * 64;
    let texel = wr * COLUMN_CELLS + vec2<i32>(lc.x >> 1u, lc.y >> 1u);
    return textureLoad(level_materials, texel, i32(k - 1u), 0).x;
}

// Downward `-z` clip-column bed probe for `LIQ_FAR_WATER` pixels (Plan 0034 Fix 2): walks
// straight down along `-z` through resident clip levels `start_level..=far.levels` up to
// `FAR_BED_MAX_M` metres (just a few bricks) to find the true solid non-liquid lakebed depth
// and material so shallow turquoise rims match close-up water across `switch_t[0]`.
struct LiquidFarBed {
    found: bool,
    depth_m: f32,
    material: u32,
};

fn liquid_far_bed_probe(p_s: vec3<f32>, start_level: u32) -> LiquidFarBed {
    let w = far.window;
    if (far.levels == 0u || w <= 0) {
        return LiquidFarBed(false, FAR_BED_MAX_M, 0u);
    }
    let vox_m = max(params.voxel_size, 1e-4);
    let max_vox = FAR_BED_MAX_M / vox_m;
    let k0 = clamp(start_level, 1u, far.levels);
    for (var k = k0; k <= far.levels; k++) {
        let cell_vox = f32(1u << k);
        let vx = i32(floor(p_s.x / cell_vox));
        let vy = i32(floor(p_s.y / cell_vox));
        var vz = i32(floor((p_s.z - 0.05) / cell_vox));
        let vz_min = i32(floor((p_s.z - max_vox) / cell_vox));
        let lo_c = clip_min(k);
        let bmin_xy = lo_c.xy * 64;
        let bmax_xy = (lo_c.xy + vec2<i32>(w)) * 64;
        if (vx < bmin_xy.x || vx >= bmax_xy.x || vy < bmin_xy.y || vy >= bmax_xy.y) {
            continue;
        }
        let bmin_z = lo_c.z * 64;
        let bmax_z = (lo_c.z + w) * 64;
        let level_base = far.table_base + (k - 1u) * u32(w * w * w);
        let mod_k = clip_min_mod(k);
        let cx = vx >> 6u;
        let cy = vy >> 6u;
        let wr_xy = wrap_rel2(vec2<i32>(cx, cy) - lo_c.xy, mod_k.xy, vec2<i32>(w));
        let wr_x = wr_xy.x;
        let wr_y = wr_xy.y;
        let lx_c = vx - cx * 64;
        let ly_c = vy - cy * 64;
        let bx = lx_c >> 3u;
        let by = ly_c >> 3u;
        let lx = u32(lx_c & 7);
        let ly = u32(ly_c & 7);
        let bit_in_word = lx + 8u * (ly & 3u);
        let y_half = ly >> 2u;

        var escalated = false;
        for (var step = 0u; step < 40u; step++) {
            if (vz < vz_min) {
                return LiquidFarBed(false, FAR_BED_MAX_M, 0u);
            }
            if (vz < bmin_z || vz >= bmax_z) {
                escalated = true;
                break;
            }
            let cz = vz >> 6u;
            let sz_mod = (cz - lo_c.z) + mod_k.z;
            let wr_z = select(sz_mod, sz_mod - w, sz_mod >= w);
            let cur_entry = chunk_table[level_base + u32(wr_x + w * (wr_y + w * wr_z))];
            if (cur_entry == ABSENT) {
                escalated = true;
                break;
            }
            if ((cur_entry & CLIP_UNIFORM_BIT) != 0u) {
                if ((cur_entry & EMPTY_BIT) != 0u) {
                    vz = cz * 64 - 1;
                    continue;
                }
                let depth_vox = max(p_s.z - f32(vz + 1) * cell_vox, 0.5 * cell_vox);
                return LiquidFarBed(true, depth_vox * vox_m, cur_entry & MATERIAL_MASK);
            }
            if ((cur_entry & EMPTY_BIT) != 0u) {
                vz = cz * 64 - 1;
                continue;
            }
            let cur_base = (cur_entry & RECORD_MASK) * RECORD_WORDS;
            let lz_c = vz - cz * 64;
            let bz = lz_c >> 3u;
            let brick_entry =
                chunk_records[cur_base + ENTRY_WORD + u32(bx + 8 * (by + 8 * bz))];
            if (brick_entry == 0u) {
                vz = cz * 64 + bz * 8 - 1;
                continue;
            }
            if ((brick_entry & FULL_BIT) == 0u) {
                let depth_vox = max(p_s.z - f32(vz + 1) * cell_vox, 0.5 * cell_vox);
                let mat = liquid_clip_level_material(k, vec3<i32>(vx, vy, vz));
                return LiquidFarBed(true, depth_vox * vox_m, mat);
            }
            let slot = shard_index(brick_entry & UNIT_MASK, 0u, params.units_per_shard);
            let lz_start = lz_c & 7;
            for (var lz = lz_start; lz >= 0; lz--) {
                let w_mask = shard_word(slot.x, slot.y + 2u * u32(lz) + y_half);
                if (((w_mask >> bit_in_word) & 1u) != 0u) {
                    let hit_vz = cz * 64 + bz * 8 + lz;
                    let depth_vox = max(p_s.z - f32(hit_vz + 1) * cell_vox, 0.5 * cell_vox);
                    let mat = liquid_clip_level_material(k, vec3<i32>(vx, vy, hit_vz));
                    return LiquidFarBed(true, depth_vox * vox_m, mat);
                }
            }
            vz = cz * 64 + bz * 8 - 1;
        }
        if (!escalated) {
            return LiquidFarBed(false, FAR_BED_MAX_M, 0u);
        }
    }
    return LiquidFarBed(false, FAR_BED_MAX_M, 0u);
}

// Walks resident clip level `k` (`1..=5`) along `o + d * t` from world distance `t_in`.
// Returns `found = true` on an opaque hit (resolving material when `resolve_mat` is true), or
// `found = false` with `t` at the level's exit distance so the caller escalates to `k + 1`.
fn liquid_walk_clip_level(
    o: vec3<f32>,
    d: vec3<f32>,
    inv: vec3<f32>,
    t_in: f32,
    k: u32,
    coarse: bool,
    resolve_mat: bool,
) -> LiquidClipHit {
    let w = far.window;
    if (w <= 0) {
        return LiquidClipHit(false, t_in, -1, 0u, k);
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
        return LiquidClipHit(false, t_in, -1, 0u, k);
    }
    var axis = -1;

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

    let max_steps = select(u32(w) * 16u + 64u, min(u32(w) * 8u + 48u, 160u), coarse);
    for (var step = 0u; step < max_steps; step++) {
        if (any(v < bmin_i) || any(v >= bmax_i)) {
            return LiquidClipHit(false, tk * cell_vox, axis, 0u, k);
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
            return LiquidClipHit(false, tk * cell_vox, axis, 0u, k);
        }
        var size = 0;
        if ((cur_entry & CLIP_UNIFORM_BIT) != 0u) {
            if ((cur_entry & EMPTY_BIT) != 0u) {
                size = 64;
            } else {
                let mat = select(0u, cur_entry & MATERIAL_MASK, resolve_mat);
                return LiquidClipHit(true, tk * cell_vox, axis, mat, k);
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
                    let mat = select(0u, liquid_clip_level_material(k, v), resolve_mat);
                    return LiquidClipHit(true, tk * cell_vox, axis, mat, k);
                } else if (coarse && k >= 2u && tk >= 12.0) {
                    // Past the near-origin zone (`t >= 12 * cell_vox`), coarse reflections treat
                    // distant L2..L5 mixed bricks as solid without decoding `brick_mask4` while
                    // keeping upward rays near `t = 0` free of water/bed self-hits (Plan 0201).
                    let mat = select(0u, liquid_clip_level_material(k, v), resolve_mat);
                    return LiquidClipHit(true, tk * cell_vox, axis, mat, k);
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
                            let mat = select(0u, liquid_clip_level_material(k, v), resolve_mat);
                            return LiquidClipHit(true, tk * cell_vox, axis, mat, k);
                        }
                    }
                }
            }
        }
        let ex = exit_cell(ok, d, inv, v, size);
        tk = ex.t;
        v = ex.v;
        axis = ex.axis;
    }
    return LiquidClipHit(false, tk * cell_vox, axis, 0u, k);
}

// Unified world-space horizon sky visibility at water surface point `p_s` (Plan 0166, Plan 0201):
// evaluates overhead cover plus 8-azimuth, 5-ring column-horizon occlusion across both the
// near `column_map` and far `level_columns` (`L1..L5`) identically for near, deep unfloored,
// and far-field water so steep canyons and alpine valleys have zero ring discontinuity.
fn liquid_surface_sky_vis(p_s: vec3<f32>) -> f32 {
    if ((params.lighting & LIGHTING_HOOK_SKY_END_IS_SKY) != 0u) {
        return 1.0;
    }
    let q = p_s + vec3<f32>(0.0, 0.0, f32(COLUMN_CELL) + 0.5);
    if (!above_column(q)) {
        return 0.0;
    }
    let rings = array<f32, 4>(96.0, 480.0, 2200.0, 11000.0);
    var vis_sum = 0.0;
    for (var k = 0u; k < 8u; k++) {
        let phi = f32(k) * (0.25 * PI);
        let u = vec2<f32>(cos(phi), sin(phi));
        var tan_h = 0.0;
        for (var r = 0u; r < 4u; r++) {
            let d = rings[r];
            let top = column_top_if_loaded(vec3<f32>(p_s.xy + u * d, p_s.z));
            if (top != COLUMN_NONE_I) {
                tan_h = max(tan_h, (f32(top) + 1.0 - q.z) / d);
            }
        }
        vis_sum += 1.0 / (1.0 + tan_h * tan_h);
    }
    return clamp(vis_sum * 0.125, 0.0, 1.0);
}

// Exact closed-form upper-column single-scattering path integral over refracted path `l_m`
// at cosine `cos_t` (Plan 0166): integrates `exp(-(sigma_t + kappa_d * cos_t) * s)` over
// `[0, l_m]` for diffuse sky (`mu = 0.7`) and direct sun (`mu = max(key_dir.z, 0.15)`).
fn liquid_inscatter(
    albedo_tint: vec3<f32>, sigma_a_eff: vec3<f32>, sigma_s: f32, sigma_t: vec3<f32>,
    e_surf_sky: vec3<f32>, e_surf_sun: vec3<f32>, l_m: f32, cos_t: f32,
) -> vec3<f32> {
    if (sigma_s <= 0.0 || l_m <= 0.0) { return vec3<f32>(0.0); }
    let s_sky = sigma_t + sigma_a_eff * (cos_t / 0.7);
    let i_sky = (vec3<f32>(1.0) - exp(-s_sky * l_m)) / max(s_sky, vec3<f32>(1e-6));
    var out = (sigma_s * albedo_tint) * (e_surf_sky * (1.0 / PI)) * i_sky;
    if (any(e_surf_sun > vec3<f32>(0.0)) && sky.key_dir.z > 0.0) {
        let s_sun = sigma_t + sigma_a_eff * (cos_t / max(sky.key_dir.z, 0.15));
        let i_sun = (vec3<f32>(1.0) - exp(-s_sun * l_m)) / max(s_sun, vec3<f32>(1e-6));
        out += (sigma_s * albedo_tint) * (e_surf_sun * (1.0 / PI)) * i_sun;
    }
    return out;
}

// Fast column-gated key light visibility for `CoarseTrace` (`Floor`/`High`) reflections:
// zero extra 3D shadow march, checking local column clearance and exponential horizon taps out
// to ~3.8 km toward `sky.key_dir` via `column_top_if_loaded` (covering clip levels 1..=5 so
// 4 km mountain ridges shadow distant water reflections and `LIQ_FAR_WATER` accurately).
fn liquid_key_vis_coarse(p_r: vec3<f32>, n_r: vec3<f32>, level_r: u32) -> f32 {
    let l = sky.key_dir;
    if (l.z <= 0.0) {
        return 0.0;
    }
    let lift = max(f32(COLUMN_CELL) + 0.5, f32(1u << level_r) + 0.5);
    let q0 = p_r + n_r * lift;
    if (!above_column(q0)) {
        return 0.0;
    }
    let dists = array<f32, 14>(
        16.0, 48.0, 112.0, 240.0, 500.0, 960.0, 1700.0,
        2800.0, 4400.0, 6800.0, 10200.0, 15000.0, 23000.0, 38000.0,
    );
    for (var i = 0; i < 14; i++) {
        let q = q0 + l * dists[i];
        let top = column_top_if_loaded(q);
        if (top != COLUMN_NONE_I && f32(top) + 1.0 > q.z) {
            return 0.0;
        }
    }
    if (clouds_bsm_active()) {
        let p_m = cloud_world_m_from_voxel(p_r, params.voxel_size, clouds.bsm_right.w);
        return cloud_bsm_transmittance(cloud_bsm_in, p_m);
    }
    return 1.0;
}

// Shades a world reflection hit at `(p_r, n_r, axis_r, mat_r, level_r)` using `bake::Store`,
// `sky_e`, emission and pre-evaluated key visibility `kv`. When `sub_depth_m > 0.0` (an
// underwater TIR/Snell internal reflection hit), sky and key irradiance arriving at the
// submerged surface are attenuated by `sigma_a_eff` through the vertical water column above
// `p_r`, leaving `emission_of(mat_r)` unattenuated by incoming light.
fn liquid_shade_hit(
    p_r: vec3<f32>,
    n_r: vec3<f32>,
    axis_r: i32,
    mat_r: u32,
    level_r: u32,
    kv: f32,
    sigma_a_eff: vec3<f32>,
    sub_depth_m: f32,
) -> vec3<f32> {
    let alb = materials[mat_r * 4u].xyz;
    let em = emission_of(mat_r);
    var e_tot = vec3<f32>(0.0);
    let has_sky = sky_on();
    var sky_vis = 0.0;
    var sky_tint = vec3<f32>(1.0);
    var got_sky = false;
    if (level_r == 0u && axis_r >= 0) {
        let v = store_voxel(p_r, n_r);
        let face = store_face(axis_r, n_r);
        let st = liquid_store_sample(v, face, has_sky);
        e_tot += st.emissive;
        sky_vis = st.sky_vis;
        sky_tint = st.sky_tint;
        got_sky = st.has_sky;
    }
    if (has_sky) {
        if (!got_sky) {
            if (level_r == 0u) {
                let lift_n = select(n_r, vec3<f32>(0.0, 0.0, 1.0), sub_depth_m > 0.0 && n_r.z >= -0.5);
                let open = n_r.z > -0.5 && above_column(p_r + lift_n * (f32(COLUMN_CELL) + 0.5));
                let open_vis = select(select(0.5, 1.0, n_r.z > 0.5), 0.9, sub_depth_m > 0.0);
                sky_vis = select(0.0, open_vis, open);
            } else {
                sky_vis = clamp(0.5 * (1.0 + n_r.z), 0.0, 1.0);
            }
        } else if (sub_depth_m > 0.0 && n_r.z >= -0.5 && n_r.z < 0.5) {
            if (above_column(p_r + vec3<f32>(0.0, 0.0, f32(COLUMN_CELL) + 1.0))) {
                sky_vis = max(sky_vis, 0.85);
            }
        }
        // Underwater downwelling light refracts into the 48.6-deg Snell cone and scatters
        // volumetrically, softening 10 cm voxel terrace risers so TIR lakebed reflections stay
        // free of stair-step moire while preserving shadows and ceilings (`n_r.z < -0.5`).
        let n_shade = select(
            n_r,
            normalize(mix(n_r, vec3<f32>(0.0, 0.0, 1.0), 0.85)),
            sub_depth_m > 0.0 && n_r.z >= -0.5,
        );
        var sky_tr = 1.0;
        var key_tr = vec3<f32>(1.0);
        if (sub_depth_m > 0.0) {
            sky_tr = luminance(exp(-sigma_a_eff * (sub_depth_m / 0.7)));
            key_tr = exp(-sigma_a_eff * (sub_depth_m / max(sky.key_dir.z, 0.15)));
        }
        e_tot += (sky_vis * sky_tr) * sky_tint * sky_open_by_normal_in(sky_e, n_shade);
        if ((sky.flags & SKY_KEY) != 0u && kv > 0.0) {
            e_tot += key_light_at(p_r, n_shade) * (kv * key_tr);
        }
    }
    return alb * (e_tot * (1.0 / PI)) + em;
}

// Result of deterministic world reflection and surface sun-shadow traces (`liquid_trace_world_hit`),
// shared by above-water reflections, submerged TIR / Snell's window internal reflections, and
// exact 3D surface sun visibility across `switch_t[0]`.
struct LiquidTraceHit {
    found: bool,
    t: f32,
    p: vec3<f32>,
    n: vec3<f32>,
    axis: i32,
    material: u32,
    level: u32,
    kv: f32,
    surf_kv: f32,
};

// Traces reflection (pass 0), `FullTrace` reflection-hit 3D sun shadow (pass 1), and water
// surface 3D sun shadow (pass 2) through the near window and resident clip levels `1..=far.levels`
// (ADR-0029). Keeps `march` and `liquid_walk_clip_level` at one call site so NVIDIA Vulkan
// pipeline builds stay fast while near and far water share identical 3D sun shadows.
fn liquid_cloud_bsm(p: vec3<f32>) -> f32 {
    if (!clouds_bsm_active()) { return 1.0; }
    return cloud_bsm_transmittance(cloud_bsm_in, cloud_world_m_from_voxel(p, params.voxel_size, clouds.bsm_right.w));
}

fn liquid_trace_world_hit(
    r_o: vec3<f32>, r_dir: vec3<f32>, need_refl: bool, full_trace: bool, submerged: bool,
    surf_p: vec3<f32>, surf_level: u32, need_surf_sun: bool,
) -> LiquidTraceHit {
    var ro = r_o;
    var rd = r_dir;
    var hit_found = false;
    var hit_t = 0.0;
    var hit_p = vec3<f32>(0.0);
    var hit_n = vec3<f32>(0.0, 0.0, 1.0);
    var hit_axis = -1;
    var hit_mat = 0u;
    var hit_level = 0u;
    var kv = 0.0;
    var surf_kv = 0.0;
    var need_refl_sun = false;

    // State-machine loop (`0` = reflection, `1` = FullTrace reflection shadow, `2` = surface
    // sun shadow): dynamic `stage` transitions prevent SPIR-V / Mesa NIR from unrolling
    // `march` + `liquid_walk_clip_level`, compiling a single shared copy of the walker.
    var stage = select(select(3u, 2u, need_surf_sun), 0u, need_refl);
    while (stage < 3u) {
        let is_shadow = stage > 0u;
        let is_surf_sun = stage == 2u;
        if (is_surf_sun) {
            ro = surf_p + vec3<f32>(0.0, 0.0, 1.0);
            rd = sky.key_dir;
        }
        let want_mat = !is_shadow;
        let shadow_level = select(hit_level, surf_level, is_surf_sun);
        let run_near = !is_shadow || shadow_level == 0u;
        var found = false;
        var t_h = 0.0;
        var p_h = vec3<f32>(0.0);
        var n_h = -rd;
        var ax_h = -1;
        var mat_h = 0u;
        var lvl_h = 0u;
        var t_far = 0.0;

        if (run_near) {
            let near_end = select(select(BIG, far.switch_t0.x, far.levels > 0u), 1.0e6, is_shadow);
            march_material = want_mat;
            // Stop at the first absent near chunk when clip levels are active so near reflection
            // rays hand off immediately to `L1..L5` instead of skipping past distant cliffs.
            sky_rule = is_shadow || far.levels > 0u;
            brick_coarse_t = select(
                select(LIQ_COARSE_ESCALATE_T, BIG, full_trace),
                LIQ_SHADOW_ESCALATE_T,
                is_shadow,
            );
            let h = march(ro, rd, near_end, false);
            brick_coarse_t = BIG;
            sky_rule = false;
            march_material = true;
            if (h.found) {
                found = true;
                t_h = h.t;
                p_h = ro + rd * h.t;
                n_h = face_normal(rd, h);
                ax_h = h.axis;
                mat_h = h.material;
                lvl_h = 0u;
            } else {
                t_far = max(dot(march_end - ro, rd), 0.0);
            }
        }
        if (!found && far.levels > 0u) {
            let inv = select(vec3<f32>(BIG), 1.0 / rd, rd != vec3<f32>(0.0));
            let start_k = select(1u, max(shadow_level, 1u), is_shadow);
            let clip_coarse = !is_shadow && !full_trace;
            let shadow_p = select(hit_p, surf_p, is_surf_sun);
            let shadow_n = select(hit_n, vec3<f32>(0.0, 0.0, 1.0), is_surf_sun);
            for (var k = start_k; k <= far.levels; k++) {
                var ok = ro;
                if (is_shadow) {
                    let cell_vox = f32(1u << k);
                    ok = shadow_p + shadow_n * max(1.0, cell_vox);
                }
                let ch = liquid_walk_clip_level(ok, rd, inv, t_far, k, clip_coarse, want_mat);
                if (ch.found) {
                    found = true;
                    t_h = ch.t;
                    p_h = ok + rd * ch.t;
                    if (ch.axis >= 0) {
                        n_h = select(
                            vec3<f32>(0.0),
                            vec3<f32>(-sign(rd[ch.axis])),
                            axis_mask(ch.axis),
                        );
                    }
                    ax_h = ch.axis;
                    mat_h = ch.material;
                    lvl_h = ch.level;
                    break;
                }
                t_far = ch.t;
            }
        }
        if (stage == 0u) {
            need_refl_sun = false;
            if (found) {
                hit_found = true;
                hit_t = t_h;
                hit_p = p_h;
                hit_n = n_h;
                hit_axis = ax_h;
                hit_mat = mat_h;
                hit_level = lvl_h;
                let key_n = select(
                    hit_n,
                    normalize(mix(hit_n, vec3<f32>(0.0, 0.0, 1.0), 0.85)),
                    submerged && hit_n.z >= -0.5,
                );
                if (sky_on() && (sky.flags & SKY_KEY) != 0u && any(key_light_at(hit_p, key_n) > vec3<f32>(0.0))) {
                    let lift_n = select(hit_n, vec3<f32>(0.0, 0.0, 1.0), submerged && hit_n.z >= -0.5);
                    if (full_trace && sky.key_dir.z > 0.0) {
                        ro = hit_p + hit_n * SHADOW_OFFSET + select(vec3<f32>(0.0), vec3<f32>(0.0, 0.0, 1.0), submerged && hit_n.z >= -0.5 && hit_n.z < 0.5);
                        rd = sky.key_dir;
                        need_refl_sun = true;
                    } else {
                        kv = liquid_key_vis_coarse(hit_p, lift_n, hit_level);
                    }
                }
            }
            stage = select(select(3u, 2u, need_surf_sun), 1u, need_refl_sun);
        } else if (stage == 1u) {
            kv = select(liquid_cloud_bsm(hit_p), 0.0, found);
            stage = select(3u, 2u, need_surf_sun);
        } else {
            surf_kv = select(liquid_cloud_bsm(surf_p), 0.0, found);
            stage = 3u;
        }
    }
    return LiquidTraceHit(hit_found, hit_t, hit_p, hit_n, hit_axis, hit_mat, hit_level, kv, surf_kv);
}

@compute @workgroup_size(8, 8, 1)
fn liquid(@builtin(global_invocation_id) gid: vec3<u32>) {
    // Uniform-control-flow read of `far` so llvmpipe shares its descriptor across lanes.
    if (far.levels > 5u) {
        return;
    }
    if (gid.x >= params.size.x || gid.y >= params.size.y) {
        return;
    }
    let px = vec2<i32>(gid.xy);
    let idx = gid.y * params.size.x + gid.x;
    let lrec = unpack_liquid_rec(liquid_rec_in[idx]);
    if (!lrec.present) {
        textureStore(liquid_mul_out, px, vec4<f32>(1.0, 1.0, 1.0, -1.0));
        return;
    }
    let ray = pixel_ray(gid.xy);
    let d = ray.d;
    let p_s = ray.o + d * lrec.t_s;
    let ex = exposure_now();
    let m = lrec.material;
    let ior = liquid_ior(m);
    let sigma_a = liquid_absorption_m(m);
    let sigma_s = liquid_scattering_m(m);
    let l_m = max(lrec.span_vox * params.voxel_size, 0.0);
    let refl_mode = (params.lighting2 >> LIGHTING2_WATER_REFL_SHIFT) & 3u;

    let tint = sample_water_tint(p_s.xy);
    let clarity_scale = mix(2.0, 1.0, tint.a);
    let sigma_a_eff = sigma_a * clarity_scale;
    let sigma_t = sigma_a_eff + vec3<f32>(sigma_s);
    let tr = exp(-sigma_t * l_m);
    let albedo_tint = clamp(materials[m * 4u].xyz * tint.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let scatter_albedo = select(
        vec3<f32>(0.0),
        albedo_tint * (vec3<f32>(sigma_s) / max(sigma_t, vec3<f32>(1e-6))),
        sigma_s > 0.0,
    );

    // Prepare the single deterministic world reflection trace shared between above-water
    // reflections and submerged TIR / Snell's window internal reflections.
    let cos_i = clamp(dot(-d, lrec.n), 0.0, 1.0);
    var fresnel = 0.0;
    var need_trace = false;
    var trace_ro = vec3<f32>(0.0);
    var trace_rd = vec3<f32>(0.0, 0.0, 1.0);

    if (!lrec.submerged) {
        if (refl_mode != WATER_REFL_OFF) {
            fresnel = liquid_fresnel(cos_i, 1.0, ior);
            var r_dir = normalize(reflect(d, lrec.n));
            let geo_up = lrec.n.z > 0.5;
            if (geo_up && r_dir.z < 0.005) {
                r_dir = normalize(vec3<f32>(r_dir.xy, 0.005));
            }
            trace_rd = r_dir;
            if (refl_mode != WATER_REFL_SKY) {
                need_trace = true;
                trace_ro = p_s + select(lrec.n * 0.05, vec3<f32>(0.0, 0.0, 0.05), geo_up);
            }
        }
    } else if (lrec.tir || lrec.t_s > 0.0) {
        fresnel = select(liquid_fresnel(cos_i, ior, 1.0), 1.0, lrec.tir);
        if (fresnel > 1e-4 && refl_mode >= WATER_REFL_COARSE) {
            var r_dir = normalize(reflect(d, lrec.n));
            let geo_down = lrec.n.z < -0.5;
            if (geo_down && r_dir.z > -0.005) {
                r_dir = normalize(vec3<f32>(r_dir.xy, -0.005));
            }
            need_trace = true;
            trace_rd = r_dir;
            trace_ro = p_s + select(lrec.n * 0.05, vec3<f32>(0.0, 0.0, -0.05), geo_down);
        }
    }

    var start_level = 1u;
    var far_vis = vec4<f32>(0.0);
    if (!lrec.submerged && lrec.far_water) {
        let rec = unpack_hit(textureLoad(hit_pos_in, px, 0), textureLoad(hit_info_in, px, 0));
        start_level = max(rec.level, 1u);
        far_vis = textureLoad(vis_in, px, 0);
    }
    let key_active = sky_on() && (sky.flags & SKY_KEY) != 0u && sky.key_dir.z > 0.0
        && (params.lighting & LIGHTING_HOOK_KEY_OFF) == 0u;
    let have_far_vis = lrec.far_water && far_vis.z > 0.5 * KEY_FROM_STORE;
    let need_surf_sun = !lrec.submerged && key_active && !have_far_vis;
    let surf_level = select(0u, start_level, lrec.far_water);

    var trace_res = LiquidTraceHit(false, 0.0, vec3<f32>(0.0), vec3<f32>(0.0, 0.0, 1.0), -1, 0u, 0u, 0.0, 0.0);
    if (need_trace || need_surf_sun) {
        trace_res = liquid_trace_world_hit(
            trace_ro, trace_rd, need_trace, refl_mode == WATER_REFL_FULL,
            lrec.submerged, p_s, surf_level, need_surf_sun,
        );
    }

    var add_rgb = vec3<f32>(0.0);
    var mul_rgb = vec3<f32>(1.0);
    var surf_t = min(lrec.t_s, 65504.0);

    if (!lrec.submerged) {
        var l_refl = vec3<f32>(0.0);
        if (refl_mode == WATER_REFL_SKY) {
            l_refl = liquid_sky_and_glint(trace_rd, m, gid.xy);
        } else if (refl_mode != WATER_REFL_OFF) {
            if (trace_res.found) {
                l_refl = liquid_shade_hit(
                    trace_res.p, trace_res.n, trace_res.axis, trace_res.material,
                    trace_res.level, trace_res.kv, vec3<f32>(0.0), 0.0,
                );
            } else {
                l_refl = liquid_sky_and_glint(trace_rd, m, gid.xy);
            }
        }
        let sin2_t = (1.0 / (ior * ior)) * max(1.0 - cos_i * cos_i, 0.0);
        let cos_t = sqrt(max(1.0 - sin2_t, 0.05));
        var sky_vis = 0.0;
        var kv_surf = 0.0;
        var e_surf_sky = vec3<f32>(0.0);
        var e_surf_sun = vec3<f32>(0.0);
        if (sky_on()) {
            sky_vis = liquid_surface_sky_vis(p_s);
            if (key_active) {
                kv_surf = select(trace_res.surf_kv, far_vis.y, have_far_vis);
            }
            e_surf_sky = sky_vis * sky_open_irradiance_in(sky_e, 5u) * ex;
            if (key_active && kv_surf > 0.0) {
                e_surf_sun = kv_surf * key_light_at(p_s, vec3<f32>(0.0, 0.0, 1.0)) * ex;
            }
        }
        if (lrec.far_water || !lrec.floor_found) {
            // Far-field or unfloored deep near water (Plan 0034 Fix 2, Plan 0166, Plan 0201):
            // probe bed depth/material starting one level finer (`max(start_level - 1u, 1u)`) so
            // dissolved pixels across `L(k) <-> L(k+1)` share the finer bed without paying L1
            // probes on distant L4/L5 water; integrate upper-column in-scatter from surface
            // irradiance, attenuate bed irradiance by Beer-Lambert depth, and zero `mul_rgb`.
            let bed = liquid_far_bed_probe(p_s, max(start_level - 1u, 1u));
            let bed_l_m = select(1000.0, bed.depth_m / cos_t, bed.found);
            let depth_m = select(max(bed.depth_m, l_m * cos_t), bed.depth_m, lrec.far_water);
            let col_l_m = select(select(1000.0, max(l_m, bed_l_m), bed.found), bed_l_m, lrec.far_water);
            let tr_far = select(vec3<f32>(0.0), exp(-sigma_t * col_l_m), bed.found);
            var c_bed = vec3<f32>(0.0);
            if (bed.found && bed.material != 0u) {
                var e_bed = vec3<f32>(0.0);
                if (sky_on()) {
                    e_bed += e_surf_sky * exp(-sigma_a_eff * (depth_m / 0.7));
                    if (any(e_surf_sun > vec3<f32>(0.0)) && sky.key_dir.z > 0.0) {
                        e_bed += e_surf_sun * exp(-sigma_a_eff * (depth_m / max(sky.key_dir.z, 0.15)));
                    }
                }
                c_bed = materials[bed.material * 4u].xyz * (e_bed * (1.0 / PI))
                    + emission_of(bed.material) * ex;
            }
            let insc = liquid_inscatter(albedo_tint, sigma_a_eff, sigma_s, sigma_t, e_surf_sky, e_surf_sun, col_l_m, cos_t);
            add_rgb = fresnel * l_refl * ex + (1.0 - fresnel) * (insc + tr_far * c_bed);
            mul_rgb = vec3<f32>(0.0);
        } else {
            var insc = liquid_inscatter(albedo_tint, sigma_a_eff, sigma_s, sigma_t, e_surf_sky, e_surf_sun, l_m, cos_t);
            // Indoor/roofed pools with no outdoor sky or key light fall back to local floor
            // irradiance using the same upper-column path integral.
            if (sigma_s > 0.0 && sky_vis <= 0.0 && kv_surf <= 0.0) {
                let rec = unpack_hit(textureLoad(hit_pos_in, px, 0), textureLoad(hit_info_in, px, 0));
                let e_local = liquid_floor_irradiance(px, rec, ex);
                insc = liquid_inscatter(albedo_tint, sigma_a_eff, sigma_s, sigma_t, e_local, vec3<f32>(0.0), l_m, cos_t);
            }
            add_rgb = fresnel * l_refl * ex + (1.0 - fresnel) * insc;
            mul_rgb = (1.0 - fresnel) * tr;
        }
    } else if (lrec.tir || lrec.t_s > 0.0) {
        // Submerged Snell's window and total internal reflection (Plan 0034 Fix 1): shade the
        // internal underwater reflection deterministically from `trace_res` and blend smoothly
        // by dielectric Fresnel across the 48.6-deg critical rim (zero 1-spp temporal noise,
        // zero brightness seam at the Snell window border).
        let eye_m = max(lrec.t_s * params.voxel_size, 0.0);
        let tr_eye = exp(-sigma_t * eye_m);
        var e_amb_surf = vec3<f32>(0.0);
        if (sky_on()) {
            e_amb_surf = (sky_open_irradiance_in(sky_e, 5u)
                + key_light_at(p_s, vec3<f32>(0.0, 0.0, 1.0))) * ex;
        }
        let fog_deep = scatter_albedo * (e_amb_surf * (1.0 / PI));
        var c_internal = vec3<f32>(0.0);
        if (fresnel > 1e-4) {
            if (need_trace && trace_res.found) {
                let total_m = eye_m + max(trace_res.t * params.voxel_size, 0.0);
                let tr_total = exp(-sigma_t * total_m);
                let hit_depth_m = max((p_s.z - trace_res.p.z) * params.voxel_size, 0.0);
                let c_hit = liquid_shade_hit(
                    trace_res.p,
                    trace_res.n,
                    trace_res.axis,
                    trace_res.material,
                    trace_res.level,
                    trace_res.kv,
                    sigma_a_eff,
                    hit_depth_m,
                );
                c_internal = tr_total * (c_hit * ex) + fog_deep * (vec3<f32>(1.0) - tr_total);
            } else {
                c_internal = fog_deep;
            }
        }
        if (lrec.tir) {
            add_rgb = c_internal;
            mul_rgb = vec3<f32>(0.0);
        } else {
            let inscatter_eye = fog_deep * (vec3<f32>(1.0) - tr_eye);
            var sky_out = vec3<f32>(0.0);
            if (!lrec.floor_found && fresnel < 1.0 && (sky_on() || night_on())) {
                let sin2_t = ior * ior * max(1.0 - cos_i * cos_i, 0.0);
                let cos_t = sqrt(max(1.0 - sin2_t, 0.0));
                let t_dir = normalize(ior * d + (ior * cos_i - cos_t) * lrec.n);
                var snell_l = sky_radiance(t_dir) + night_body_disc(t_dir);
                if (night_on()) {
                    let sigma_wave = 0.020 * min(liquid_wave_scale(m), 2.0);
                    snell_l += night_sky_reflected(t_dir, gid.xy, sigma_wave);
                }
                sky_out = (1.0 - fresnel) * tr_eye * snell_l * ex;
            }
            add_rgb = fresnel * c_internal + sky_out + (1.0 - fresnel) * inscatter_eye;
            mul_rgb = select(vec3<f32>(0.0), (1.0 - fresnel) * tr_eye, lrec.floor_found);
        }
        surf_t = 0.0;
    } else {
        // Submerged ray that stayed inside liquid all the way to the underwater hit or window edge.
        var inscatter = vec3<f32>(0.0);
        if (sigma_s > 0.0) {
            var e_amb = vec3<f32>(0.0);
            if (lrec.floor_found) {
                let rec = unpack_hit(
                    textureLoad(hit_pos_in, px, 0),
                    textureLoad(hit_info_in, px, 0),
                );
                e_amb = liquid_floor_irradiance(px, rec, ex);
            } else if (sky_on()) {
                e_amb = (sky_open_irradiance_in(sky_e, 5u)
                    + key_light_at(p_s, vec3<f32>(0.0, 0.0, 1.0))) * ex;
            }
            inscatter = scatter_albedo * (e_amb * (1.0 / PI)) * (vec3<f32>(1.0) - tr);
        }
        add_rgb = inscatter;
        mul_rgb = tr;
        surf_t = 0.0;
    }

    textureStore(
        liquid_add_out,
        px,
        vec4<f32>(clamp(add_rgb, vec3<f32>(0.0), vec3<f32>(HDR_MAX)), 0.0),
    );
    textureStore(liquid_mul_out, px, vec4<f32>(mul_rgb, surf_t));
}
