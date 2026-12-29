// The composite pass: turns the hit buffer, the translucent layers and the irradiance into
// the `rgba8unorm` target the presenter draws. Compiled after common.wgsl, mirror.wgsl,
// hitrec.wgsl, sky_atmosphere.wgsl, sky.wgsl and color.wgsl, whose bindings
// (group 0: the material rows, the mirror, the sky), hit-record helpers, sky lookups and colour
// layers it uses.
//
// Bindings, group 2:
//   0  texture_2d<f32>   hit_pos_in      the hit pass's rgba32float position + t
//   1  texture_2d<u32>   hit_info_in     the hit pass's rgba16uint normal, material, flags
//   2  texture_2d<f32>   layer_in        the hit pass's rgba16float translucent solid's
//                                        reflected light before exposure in rgb (ADR-0047), or
//                                        in the steps view its walk counters
//   3  texture_2d<f32>   irradiance_in   the irradiance at each hit, rgb: the filter's
//                                        output (a -1 where the texel passed around it), or
//                                        with the filter off the temporal pass's accumulated
//                                        emissive part
//   4  storage texture   target_tex      rgba8unorm (composite_target_ldr.wgsl) or rgba16float
//                                        (composite_target_hdr.wgsl) output
//   5  texture_2d<f32>   liquid_add_in   optical liquid pre-exposed reflected + in-scatter
//                                        radiance (`liquid.wgsl`, ADR-0029), reclaimed from
//                                        pre-ADR-0113 duplicate hit bindings
//   6  texture_2d<f32>   liquid_mul_in   optical liquid `(1 - F) * T` transmittance in rgb and
//                                        surface `t` in a (`-1` on dry pixels)
//   7  texture_2d<f32>   indirect_in     the probe gather's indirect irradiance on the
//                                        lighting grid, rgb; read with Params.lighting bit 12
//   8  storage, rw       meter_tiles     the exposure meter (exposure.rs): per workgroup, at
//                                        `workgroup_id.y * workgroups.x + workgroup_id.x`, the
//                                        sum over its pixels of `clamp(log2(max(Y, 2^-16)),
//                                        -16, 16)` of the shaded radiance before exposure and
//                                        the tone map, their count, the count of those
//                                        that are sky (a miss), and 0; written in the
//                                        shaded view only
//   9  texture_2d<u32>   transmit_in     the hit pass's r32uint transmittance per channel,
//                                        rgb9e5 (`t9e5_unpack`)
//  10  texture_2d<f32>   direct_acc_in   the temporal pass's accumulated direct part (rgb),
//                                        read with the filter off and where a texel passed
//                                        around it (as are 11 to 13)
//  11  texture_2d<f32>   vis_in          this frame's visibility samples (1 in a where the sky
//                                        ray was cast), read with the filter off
//  12  texture_2d<f32>   pair_in         the visibility pair the temporal pass wrote this frame,
//                                        read with the filter off, and by `open_weight`
//  13  uniform           sky_e           `E_sky` per direction, read with the filter off
//  14  storage, read     marks           the entity mirror's marks (ADR-0074): two words per
//                                        instance slot, its owner and its mark
//                                        (`svet_render::Mark::words`)
//  15  texture_2d<f32>   aerial_in       the aerial-perspective volume (sky_aerial.wgsl;
//                                        `aerial_at`), or under SKY_AERIAL_BRUTE each pixel's
//                                        term at its hit
//  16  texture_3d<f32>   froxel_in       world-meter 3D froxel participating-media volume
//                                        (`froxel.wgsl`, ADR-0133; pre-exposed `L_in` in rgb,
//                                        transmittance `T` in a)
//  17  storage, read     night_data      night sky catalogue and bodies (night.wgsl, ADR-0032)
//  18  texture_2d<f32>   spec_in         light-pass pre-exposed view-dependent GGX specular
//                                        and reflection radiance (`shade.wgsl`, ADR-0128)
//  19  texture_2d<f32>   skirt_in        Tier 2 far skirt (`far_skirt.wgsl`, ADR-0142;
//                                        pre-exposed rgb + `t_km` in a, 1x1 zero sentinel off)
//
// Per view: `shaded` is the Lambertian `albedo * tint * E / PI` of a hit (E the direct
// irradiance plus, with Params.lighting bit 12, the probes' indirect irradiance) plus its
// material's
// emission under the frame's scale (none in the cutaway view; the cutaway's flat
// sky on a miss in that view, else `sky_radiance` plus `body_disc` of the pixel's ray with a sky set, else black), filtered by the translucent solid in front of it,
// `reflected * exposure + T * c` (ADR-0047), all
// pre-exposed (ADR-0033: the irradiance arrives pre-exposed, and the absolute terms, emission,
// the layers, the sky and the probes' indirect irradiance, are multiplied by `exposure_now()`
// where they join it), tone mapped (`Lighting::tone_map`: ACES or the identity clamp) and
// display-encoded by `pow(c, 1 / 2.2)`; `normals` writes a hit's shading normal as
// `n * 0.5 + 0.5`, linear, and a miss as `shaded` does; `hitmask` white on a hit;
// `steps` the counters over 255; `albedo` the hit's albedo through the solid's `T`, its
// reflected share at unit light added; in the shaded and albedo views a world hit's albedo
// takes the colour layers (`hit_albedo`).
// In the shaded and albedo views a marked entity's pixels mix toward its mark's colour by
// its tint, and its outline replaces a pixel with the colour (`mark_at`).

@group(1) @binding(1) var cloud_frame_in: texture_2d<f32>;
@group(1) @binding(2) var cloud_sky_in: texture_2d<f32>;

@group(2) @binding(0) var hit_pos_in: texture_2d<f32>;
@group(2) @binding(1) var hit_info_in: texture_2d<u32>;
@group(2) @binding(2) var layer_in: texture_2d<f32>;
@group(2) @binding(3) var irradiance_in: texture_2d<f32>;
// Binding 4 (`target_tex`) is declared by `composite_target_ldr.wgsl` (rgba8unorm) or
// `composite_target_hdr.wgsl` (rgba16float). The shaded view stores linear radiance before
// exposure instead of `display` of it when FSR 2's variant overrides `HDR_TARGET` to true.
override HDR_TARGET: bool = false;
@group(2) @binding(5) var liquid_add_in: texture_2d<f32>;
@group(2) @binding(6) var liquid_mul_in: texture_2d<f32>;
@group(2) @binding(7) var indirect_in: texture_2d<f32>;
@group(2) @binding(8) var<storage, read_write> meter_tiles: array<vec4<f32>>;
@group(2) @binding(9) var transmit_in: texture_2d<u32>;
@group(2) @binding(10) var direct_acc_in: texture_2d<f32>;
@group(2) @binding(11) var vis_in: texture_2d<f32>;
@group(2) @binding(12) var pair_in: texture_2d<f32>;
@group(2) @binding(13) var<uniform> sky_e: array<vec4<f32>, 6>;
@group(2) @binding(14) var<storage, read> marks: array<u32>;
@group(2) @binding(15) var aerial_in: texture_2d<f32>;
@group(2) @binding(16) var froxel_in: texture_3d<f32>;
@group(2) @binding(18) var spec_in: texture_2d<f32>;
@group(2) @binding(19) var skirt_in: texture_2d<f32>;

// A slot's owner word (`svet_render::Mark::words`): the owner's first slot in bits 0..10 and
// MARK_LIVE, so `& MARK_OWNER` is 0 for no entity and differs between two entities.
const MARK_LIVE: u32 = 2048u;
const MARK_OWNER: u32 = 4095u;
const MARK_OUTLINE: u32 = 4096u;
const MARK_TINT_SHIFT: u32 = 13u;
const MARK_SLOT_MASK: u32 = 2047u;

// The workgroup's meter partial sums: log2 luminance, pixel count, sky pixel count, 0.
var<workgroup> meter_sum: array<vec4<f32>, 64>;

// The prelude's LIGHTING_INDIRECT, a `Params::lighting` bit: the probe gather ran and its
// irradiance adds to the direct one.

// The irradiance at lighting texel `q`: the filter's rgb, or with the filter off the temporal
// pass's accumulation, its emissive rgb plus the accumulated direct rgb plus the pair's sky
// term where the ray was cast (`sky_pair_term`); with the indirect flag, the gathered indirect
// rgb added. A texel that passed around the filter (its variance -1, atrous.wgsl) holds the
// accumulation as it is and takes the same sum as with the filter off.
fn irradiance_at(q: vec2<i32>, indirect_mul: vec3<f32>) -> vec3<f32> {
    let v = textureLoad(irradiance_in, q, 0);
    var e = v.xyz;
    if ((params.lighting & LIGHTING_FILTER_OFF) != 0u || v.w < 0.0) {
        e += textureLoad(direct_acc_in, q, 0).xyz;
        let rec = unpack_hit(textureLoad(hit_pos_in, q, 0), textureLoad(hit_info_in, q, 0));
        e += sky_pair_term_for(sky_e, textureLoad(pair_in, q, 0).x, textureLoad(vis_in, q, 0).a, rec.n, rec.entity) * light_ramp_far(rec);
    }
    if ((params.lighting & LIGHTING_INDIRECT) != 0u) {
        e += textureLoad(indirect_in, q, 0).xyz * (indirect_mul * exposure_now());
    }
    return e;
}

// The ACES filmic curve fitted by Narkowicz (2015), per channel, clamped to [0, 1].
fn aces(x: vec3<f32>) -> vec3<f32> {
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), vec3<f32>(0.0), vec3<f32>(1.0));
}

// The pre-exposed radiance `x` tone mapped and display-encoded.
fn display(x: vec3<f32>) -> vec3<f32> {
    var m = clamp(x, vec3<f32>(0.0), vec3<f32>(1.0));
    if ((params.lighting & LIGHTING_IDENTITY_TONE_MAP) == 0u) {
        m = aces(max(x, vec3<f32>(0.0)));
    }
    return pow(m, vec3<f32>(1.0 / 2.2));
}

@compute @workgroup_size(8, 8, 1)
fn composite(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
    @builtin(workgroup_id) wid: vec3<u32>,
    @builtin(num_workgroups) groups: vec3<u32>,
) {
    // Uniform-control-flow read of `far` so llvmpipe shares its descriptor across lanes.
    if (far.levels > 5u) {
        return;
    }
    var m = vec4<f32>(0.0, 0.0, 0.0, -16.0);
    if (gid.x < params.size.x && gid.y < params.size.y) {
        m = composite_px(vec2<i32>(gid.xy));
    }
    if (view_mode() == VIEW_SHADED) {
        meter_sum[lane] = m;
        workgroupBarrier();
        for (var stride = 32u; stride > 0u; stride >>= 1u) {
            if (lane < stride) {
                meter_sum[lane] += meter_sum[lane + stride];
            }
            workgroupBarrier();
        }
        if (lane == 0u) {
            meter_tiles[wid.y * groups.x + wid.x] = meter_sum[0];
        }
    }
}

// The meter's term of radiance `c` before exposure: its clamped log2 luminance, a count, a
// count of 1 when the pixel is sky (`sky`: a miss), and 0.
fn meter_of(c: vec3<f32>, sky: bool) -> vec4<f32> {
    let l = clamp(log2(max(luminance(c), exp2(-16.0))), -16.0, 16.0);
    return vec4<f32>(l, 1.0, select(0.0, 1.0, sky), 0.0);
}

// The two mark words of the entity hit at `px`, zeros for any other hit or a miss.
fn mark_words_at(px: vec2<i32>) -> vec2<u32> {
    let f = textureLoad(hit_info_in, px, 0).w;
    if ((f & (HIT_FOUND | HIT_ENTITY)) != (HIT_FOUND | HIT_ENTITY)) {
        return vec2<u32>(0u);
    }
    let s = 2u * (hit_entity_instance(f) & MARK_SLOT_MASK);
    return vec2<u32>(marks[s], marks[s + 1u]);
}

fn mark_color(w: vec2<u32>) -> vec3<f32> {
    return vec3<f32>(vec3<u32>(w.y, w.y >> 8u, w.y >> 16u) & vec3<u32>(255u)) / 255.0;
}

// Pixel `px`'s mark, ADR-0074: the colour and how much of it. A pixel whose owner differs
// from a neighbour's (an entity against the world or another entity) takes the outline's
// colour of the marked side, its own side first; else a marked entity's pixel its tint.
fn mark_at(px: vec2<i32>) -> vec4<f32> {
    if ((params.flags & FLAG_ANY_MARKS) == 0u) {
        return vec4<f32>(0.0);
    }
    let w = mark_words_at(px);
    let own = w.x & MARK_OWNER;
    let size = vec2<i32>(params.size);
    for (var i = 0; i < 4; i++) {
        let q = px + select(vec2<i32>(0, 1 - 2 * (i & 1)), vec2<i32>(1 - 2 * (i & 1), 0), i < 2);
        if (any(q < vec2<i32>(0)) || any(q >= size)) {
            continue;
        }
        let n = mark_words_at(q);
        if ((n.x & MARK_OWNER) == own) {
            continue;
        }
        if ((w.x & MARK_OUTLINE) != 0u) {
            return vec4<f32>(mark_color(w), 1.0);
        }
        if ((n.x & MARK_OUTLINE) != 0u) {
            return vec4<f32>(mark_color(n), 1.0);
        }
    }
    return vec4<f32>(mark_color(w), f32((w.x >> MARK_TINT_SHIFT) & 255u) / 255.0);
}

// The pre-exposed radiance `display` takes to display colour `d` (in [0, 1)): the encode
// undone, then the ACES curve's inverse (the root of its quadratic) unless the tone map is the
// identity. FSR 2's variant mixes a mark in radiance, before its tone pass.
fn undisplay(d: vec3<f32>) -> vec3<f32> {
    let m = pow(clamp(d, vec3<f32>(0.0), vec3<f32>(0.999)), vec3<f32>(2.2));
    if ((params.lighting & LIGHTING_IDENTITY_TONE_MAP) != 0u) {
        return m;
    }
    let a = 2.51 - 2.43 * m;
    let b = 0.03 - 0.59 * m;
    return (-b + sqrt(b * b + 4.0 * a * 0.14 * m)) / (2.0 * a);
}

// Weather surface parameters resolved once per pixel in `composite.wgsl` (`ADR-0031`).
struct WeatherSurface {
    sky_open: f32,
    snow_open: f32,
    basin_depth_m: f32,
    puddle_mask: f32,
    n_slope: vec3<f32>,
};

fn resolve_weather_surface(rec: HitRecord, px: vec2<i32>, ray_d: vec3<f32>) -> WeatherSurface {
    var ws = WeatherSurface(1.0, 1.0, 0.0, 0.0, rec.n);
    if (!weather_active() || !rec.found) {
        return ws;
    }
    let fall = weather_fall_sample(rec.p, rec.n);
    ws.sky_open = fall.x;
    ws.snow_open = fall.x;
    ws.basin_depth_m = fall.z;
    // Outer conifer boughs beneath upper foliage whorls still catch snow shelves when open
    // to local upward sky visibility (`pair_in`), while caves and roofed interiors stay dry.
    if (weather.moisture.w > 0.0 && weather_is_foliage(rec.material) && rec.n.z > 0.25) {
        let pair = textureLoad(pair_in, px, 0);
        if (pair.a > 0.0) {
            let bough_open = smoothstep(0.40, 0.75, pair.x) * smoothstep(0.25, 0.60, rec.n.z);
            ws.snow_open = max(ws.snow_open, bough_open);
        }
    }
    let excluded = weather_surface_excluded(rec.material, rec.entity, rec.under_liquid);
    var has_snow = weather.moisture.w > 0.0;
    if (!has_snow && weather_zones_active()) {
        let z = weather_zone_at(rec.p * weather_voxel_size_m());
        has_snow = z.w > 0.5 && abs(z.x - 1.0) < 0.25;
    }
    if (has_snow && ws.snow_open > 0.0 && !excluded && rec.level == 0u) {
        let nf = shadow_normal_of(rec, ray_d);
        let v = store_voxel(rec.p, nf);
        ws.n_slope = gradient27_normal(Hit(true, v, 0, 0.0, 0u), rec.n);
    }
    let snow_w = weather_snow_weight(rec.p, ws.n_slope, ws.snow_open);
    ws.puddle_mask = weather_puddle_mask(
        rec.material,
        rec.p,
        rec.n,
        rec.entity,
        rec.under_liquid,
        ws.sky_open,
        ws.basin_depth_m,
        snow_w,
    );
    return ws;
}

// The albedo of hit `rec` at pixel `px`: its material row's, times the colour layers
// (color.wgsl) at the voxel behind the hit's entry face where `color_on` finds one, the grain
// faded by the voxel's size on screen in output pixels. An entity hit keeps its row's albedo.
fn hit_albedo(rec: HitRecord, px: vec2<i32>, ws: WeatherSurface) -> vec3<f32> {
    let base = materials[rec.material * 4u].xyz;
    var a = base;
    if (!rec.entity && color_on(rec.material)) {
        let nf = shadow_normal_of(rec, pixel_ray(vec2<u32>(px)).d);
        a = colored_albedo(
            base,
            rec.material,
            store_voxel(rec.p, nf),
            rec.p,
            nf,
            voxel_output_px(vec2<u32>(px), rec.t),
            rec.t,
        );
    }
    if (rec.subvoxel != 0u) {
        // Subtle root-to-tip self-occlusion and sunlit-tip warmth (`ADR-0129`, `Plan 0127 Phase 1`).
        switch rec.subvoxel {
            case 1u: { a *= vec3<f32>(0.70, 0.74, 0.66); }
            case 2u: { a *= vec3<f32>(0.97, 1.00, 0.94); }
            default: { a *= vec3<f32>(1.14, 1.15, 0.90); }
        }
    }
    if (weather_active()) {
        a = weather_shade_albedo(
            a,
            rec.material,
            rec.p,
            ws.n_slope,
            rec.entity,
            rec.under_liquid,
            ws.sky_open,
            ws.snow_open,
            ws.puddle_mask,
        );
    }
    return a;
}

// Geometric screen-space normal variance at `px` from immediate hit-buffer neighbours
// (Kaplanyan 2016, ADR-0128), matching `shade.wgsl::shade_normal_variance`.
fn composite_normal_variance(px: vec2<i32>, n: vec3<f32>) -> f32 {
    let size = vec2<i32>(params.size);
    var dn_x = vec3<f32>(0.0);
    let qx = vec2<i32>(select(px.x - 1, px.x + 1, px.x + 1 < size.x), px.y);
    if (qx.x >= 0 && qx.x < size.x && qx.x != px.x) {
        let ix = textureLoad(hit_info_in, qx, 0);
        if ((ix.w & HIT_FOUND) != 0u) {
            let nx = octa16_decode(ix.xy);
            if (dot(nx, n) > 0.0) {
                dn_x = nx - n;
            }
        }
    }
    var dn_y = vec3<f32>(0.0);
    let qy = vec2<i32>(px.x, select(px.y - 1, px.y + 1, px.y + 1 < size.y));
    if (qy.y >= 0 && qy.y < size.y && qy.y != px.y) {
        let iy = textureLoad(hit_info_in, qy, 0);
        if ((iy.w & HIT_FOUND) != 0u) {
            let ny = octa16_decode(iy.xy);
            if (dot(ny, n) > 0.0) {
                dn_y = ny - n;
            }
        }
    }
    return min(0.25 * (dot(dn_x, dn_x) + dot(dn_y, dn_y)), 0.18);
}

// The media section (ADR-0030, ADR-0133): pre-exposed radiance `c` under exposure `ex`, seen
// from altitude `h_m` metres along unit direction `d` at `t_m` metres, under the aerial
// perspective volume `ap` (`aerial_at`'s texel). Retained as the probe entry point for
// `gpu_aerial.rs`; live frames compose `media_at` (`> 96 m` shadowed haze/mist in `aerial_in`)
// followed by `apply_froxel` (`[0.5 m, 96.0 m]` 3D froxel volume).
fn media(c: vec3<f32>, ap: vec4<f32>, h_m: f32, d: vec3<f32>, t_m: f32, ex: f32, w: f32) -> vec3<f32> {
    var o = c;
    let lut_keep = select(1.0, 1.0, transmittance(max(h_m, 0.0), 1.0).x >= 0.0);
    if ((sky.flags & SKY_AERIAL) != 0u) {
        o = o * mix(1.0, ap.a, w) + ap.xyz * (w * ex * lut_keep / sky.view_scale);
    }
    if (sky.mist.x > 0.0) {
        let tr = mix(1.0, exp(-mist_depth(h_m, d.z, t_m)), w);
        o = o * tr + (1.0 - tr) * (0.60 * sky_e[5].xyz / PI) * ex;
    }
    return o;
}

const FROXEL_NEAR_M: f32 = 0.5;
const FROXEL_FAR_M: f32 = 96.0;
const FROXEL_LOG_RATIO: f32 = 5.2574954;

fn froxel_voxel_size_m() -> f32 {
    return select(
        select(0.10, sky.voxel_size, sky.voxel_size > 0.0),
        params.voxel_size,
        params.voxel_size > 0.0,
    );
}

fn froxel_tap_z(q_xy: vec2<i32>, s: f32, dim_z: i32) -> vec4<f32> {
    if (s <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    if (s <= 1.0) {
        let first = textureLoad(froxel_in, vec3<i32>(q_xy, 0), 0);
        return mix(vec4<f32>(0.0, 0.0, 0.0, 1.0), first, s);
    }
    let zf = min(s - 1.0, f32(dim_z - 1));
    let z0 = min(i32(floor(zf)), dim_z - 1);
    let z1 = min(z0 + 1, dim_z - 1);
    let fz = zf - f32(z0);
    let a = textureLoad(froxel_in, vec3<i32>(q_xy, z0), 0);
    if (z1 == z0 || fz <= 0.0) {
        return a;
    }
    let b = textureLoad(froxel_in, vec3<i32>(q_xy, z1), 0);
    return mix(a, b, fz);
}

// World-meter 3D froxel participating-media lookup (`froxel_in`, ADR-0133): returns pre-exposed
// `(L_in, T)` integrated over `[0.5 m, min(t_m, 96.0 m)]`, biasing solid surface hits one slice
// toward the camera and applying a `2 x 2` relative-depth (`|z_n - z| / max(z, 0.1)`) bilateral
// XY tap over `hit_pos_in` so `5 cm` walls and lancet mullions never bleed lit air from behind
// or beside them.
fn froxel_at(px: vec2<i32>, t_m: f32, solid_hit: bool) -> vec4<f32> {
    if ((params.lighting2 & LIGHTING2_FROXEL) == 0u || view_of(vec2<u32>(px)) != 0u) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    if (t_m <= FROXEL_NEAR_M) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let dim = vec3<i32>(textureDimensions(froxel_in));
    if (dim.z <= 1) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let clamped_m = clamp(t_m, FROXEL_NEAR_M, FROXEL_FAR_M);
    var s = log(clamped_m / FROXEL_NEAR_M) / FROXEL_LOG_RATIO * f32(dim.z);
    if (solid_hit && t_m < FROXEL_FAR_M) {
        s = max(s - 1.0, 0.0);
    }
    if (s <= 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let v = params.views[0];
    let rect_sz = vec2<f32>(max(v.rect.zw, vec2<u32>(1u)));
    let uv = clamp(
        (vec2<f32>(px) + 0.5 + v.jitter - vec2<f32>(v.rect.xy)) / rect_sz,
        vec2<f32>(0.0),
        vec2<f32>(1.0),
    );
    let dim_xy_f = vec2<f32>(f32(dim.x), f32(dim.y));
    let p = uv * dim_xy_f - 0.5;
    let base = vec2<i32>(floor(p));
    let f = p - vec2<f32>(base);
    let hi = vec2<i32>(dim.x - 1, dim.y - 1);
    let screen_hi = vec2<i32>(params.size) - vec2<i32>(1);
    let vox_m = froxel_voxel_size_m();
    let denom_z = max(clamped_m, 0.1);
    var acc = vec4<f32>(0.0);
    var w_sum = 0.0;
    var best_rel = 1.0e9;
    var best_tap = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    for (var dy = 0; dy < 2; dy++) {
        let wy = select(1.0 - f.y, f.y, dy == 1);
        for (var dx = 0; dx < 2; dx++) {
            let wx = select(1.0 - f.x, f.x, dx == 1);
            let q = clamp(base + vec2<i32>(dx, dy), vec2<i32>(0), hi);
            let q_uv = (vec2<f32>(q) + 0.5) / dim_xy_f;
            let q_px = clamp(
                vec2<i32>(floor(vec2<f32>(v.rect.xy) + q_uv * rect_sz - v.jitter)),
                vec2<i32>(0),
                screen_hi,
            );
            let raw_qn = textureLoad(hit_pos_in, q_px, 0).w;
            let z_n = select(FROXEL_FAR_M, min(raw_qn * vox_m, FROXEL_FAR_M), raw_qn < BIG);
            let rel_d = abs(z_n - clamped_m) / denom_z;
            let w = (wx * wy) * exp(-rel_d * rel_d * 260.0);
            let tap = froxel_tap_z(q, s, dim.z);
            acc += w * tap;
            w_sum += w;
            if (rel_d < best_rel) {
                best_rel = rel_d;
                best_tap = tap;
            }
        }
    }
    if (w_sum > 1e-5) {
        return acc / w_sum;
    }
    return best_tap;
}

fn apply_froxel(px: vec2<i32>, t_m: f32, solid_hit: bool, c: vec3<f32>) -> vec3<f32> {
    if ((params.lighting2 & LIGHTING2_FROXEL) == 0u) {
        return c;
    }
    let fr = froxel_at(px, t_m, solid_hit);
    return c * fr.a + fr.xyz;
}

fn weather_haze_ambient(ex: f32) -> vec3<f32> {
    if (!sky_on()) {
        return vec3<f32>(0.0);
    }
    return (0.60 * sky_e[5].xyz * (1.0 / PI)) * ex;
}

// Applies 3D froxel participating media (`[0.5 m, 96.0 m]`) plus Koschmieder weather haze
// (`ADR-0031`, `150 m` range floor at `haze = 1.0, washout = 0.0`): froxels integrate the
// shadowed `[0.5 m, t_cov]` segment when active while analytic Beer-Lambert covers any far
// `[96 m, t_m]` and near `[0, 0.5 m]` + solid-bias residual (or full `[0, t_m]` when
// `volumetrics == Off`).
fn apply_froxel_and_weather(
    px: vec2<i32>,
    t_m: f32,
    solid_hit: bool,
    open_w: f32,
    c_in: vec3<f32>,
    ex: f32,
) -> vec3<f32> {
    let sigma_w = weather_haze_sigma_m();
    let has_haze = sigma_w > 0.0 && open_w > 0.0;
    let amb = select(vec3<f32>(0.0), weather_haze_ambient(ex), has_haze);
    let froxel_covers =
        (params.lighting2 & LIGHTING2_FROXEL) != 0u && view_of(vec2<u32>(px)) == 0u;
    if (has_haze && !froxel_covers) {
        let tr = mix(1.0, exp(-sigma_w * max(t_m, 0.0)), open_w);
        return c_in * tr + (1.0 - tr) * amb;
    }
    var c = c_in;
    if (has_haze && t_m > FROXEL_FAR_M) {
        let tr_far = mix(1.0, exp(-sigma_w * (t_m - FROXEL_FAR_M)), open_w);
        c = c * tr_far + (1.0 - tr_far) * amb;
    }
    c = apply_froxel(px, t_m, solid_hit, c);
    if (has_haze) {
        let dim_z = textureDimensions(froxel_in).z;
        var covered_m = 0.0;
        if (dim_z > 1u && t_m > FROXEL_NEAR_M) {
            let clamped_m = clamp(t_m, FROXEL_NEAR_M, FROXEL_FAR_M);
            var s = log(clamped_m / FROXEL_NEAR_M) / FROXEL_LOG_RATIO * f32(dim_z);
            if (solid_hit && t_m < FROXEL_FAR_M) {
                s = max(s - 1.0, 0.0);
            }
            if (s > 0.0) {
                let t_cov = FROXEL_NEAR_M * exp((s / f32(dim_z)) * FROXEL_LOG_RATIO);
                covered_m = max(min(t_cov, FROXEL_FAR_M) - FROXEL_NEAR_M, 0.0);
            }
        }
        let rem_near_m = max(min(t_m, FROXEL_FAR_M) - covered_m, 0.0);
        if (rem_near_m > 0.0) {
            let tr_near = mix(1.0, exp(-sigma_w * rem_near_m), open_w);
            c = c * tr_near + (1.0 - tr_near) * amb;
        }
    }
    return c;
}

// The foot of the hit's ramp in `hit_open_weight`: a hit whose sky share is at or under it
// takes no medium of its own; an open wall (about 0.5) reaches the top, 4 OPEN_X0.
const OPEN_X0: f32 = 0.125;

// Exact mip-5 max-height fast-accept over the 23-voxel padded footprint `[raw - 23, raw + 23]`
// around `q.xy`: returns `true` only when every `column_top` texel in the footprint is
// mathematically guaranteed `<= q.z - 1` (100% bit-identical to testing every mip-0 tap in
// `hit_open_weight`, Plan 0190 Phase 2).
fn footprint_all_above_mip5(q: vec3<f32>) -> bool {
    let raw = vec2<i32>(floor(q.xy));
    let q_min = raw - vec2<i32>(23);
    let q_max = raw + vec2<i32>(23);
    let lo = params.window_min.xy * 64;
    let hi = (params.window_min.xy + params.window_size.xy) * 64 - vec2<i32>(1);
    let in_near = all(q_min >= lo) && all(q_max <= hi);
    let out_near = q_max.x < lo.x || q_min.x > hi.x || q_max.y < lo.y || q_min.y > hi.y;
    if (!in_near && !(out_near && far.levels > 0u && far.window > 0)) {
        return false;
    }
    var mx = COLUMN_NONE_I;
    if (in_near) {
        let c_lo = vec2<i32>(q_min.x >> 6u, q_min.y >> 6u);
        let c_hi = vec2<i32>(q_max.x >> 6u, q_max.y >> 6u);
        let w = params.window_size.xy;
        let m = window_min_mod().xy;
        for (var cy = c_lo.y; cy <= c_hi.y; cy++) {
            for (var cx = c_lo.x; cx <= c_hi.x; cx++) {
                let tile = wrap_rel2(vec2<i32>(cx, cy) - params.window_min.xy, m, w);
                mx = max(mx, textureLoad(column_map, tile, 5).x);
            }
        }
    }
    if (far.levels > 0u) {
        let far_mx = level_columns_mip5_max(q_min, q_max);
        if (far_mx == 2147483647) {
            return false;
        }
        mx = max(mx, far_mx);
    }
    return q.z >= f32(mx + 1);
}

// Whether hit `rec` sits in genuinely open outdoor air rather than under a closed roof or at
// the bottom of a narrow skylight/oculus shaft (Plan 0155 Phase 4c). Checking four upward
// 45-degree surrounding columns (`+-22, +22`) with a `0.5..0.75` ramp preserves outdoor slopes,
// canyons and vertical exterior walls (3..4/4 open) while rejecting narrow interior roof
// openings such as a lantern oculus (<= 2/4 open everywhere inside radius 20).
fn hit_open_weight(px: vec2<i32>, rec: HitRecord) -> f32 {
    if (!rec.found) {
        return 1.0;
    }
    let lift = max(f32(COLUMN_CELL) + 0.5, f32(1u << rec.level) + 0.5);
    let hit_air = rec.p + rec.n * lift;
    var surround = 1.0;
    if (!footprint_all_above_mip5(hit_air)) {
        var open_cnt = 0.0;
        for (var k = 0; k < 5; k++) {
            var off = vec3<f32>(0.0);
            if (k == 1) {
                off = vec3<f32>(22.0, 0.0, 22.0);
            } else if (k == 2) {
                off = vec3<f32>(-22.0, 0.0, 22.0);
            } else if (k == 3) {
                off = vec3<f32>(0.0, 22.0, 22.0);
            } else if (k == 4) {
                off = vec3<f32>(0.0, -22.0, 22.0);
            }
            let ok = above_column(hit_air + off);
            if (k == 0) {
                if (!ok) {
                    return 0.0;
                }
            } else if (ok) {
                open_cnt += 1.0;
            }
        }
        surround = smoothstep(0.5, 0.75, 0.25 * open_cnt);
        if (surround <= 0.0) {
            return 0.0;
        }
    }
    var x = 1.0;
    let pair = textureLoad(pair_in, px, 0);
    x = select(x, pair.x, pair.a > 0.0);
    return surround * smoothstep(OPEN_X0, 4.0 * OPEN_X0, x);
}

// Continuous handoff distance into `sky_aerial` (`32^3`, slice 0 ending at `31.25 m` and slice 1
// ending at `125.0 m`): while `froxel_on` holds, hits inside `FROXEL_FAR_M` (`96.0 m`) stay
// inside slice 0 (`<= 31.25 m`, where far direct scatter and far mist are 0) so slice 1's
// `[96 m, 125 m]` far mist never leaks onto `< 96 m` hits, ramping smoothly to `125.0 m` across
// `[96.0 m, 125.0 m]`.
fn aerial_t_handoff(t_m: f32, froxel_on: bool) -> f32 {
    if (!froxel_on || (sky.mist.x <= 0.0 && sky.haze <= 2.0)) {
        return t_m;
    }
    if (t_m <= FROXEL_FAR_M) {
        return t_m * (31.25 / FROXEL_FAR_M);
    }
    if (t_m < 125.0) {
        return mix(31.25, 125.0, (t_m - FROXEL_FAR_M) / (125.0 - FROXEL_FAR_M));
    }
    return t_m;
}

// Far aerial perspective and `> 96 m` shadowed ground mist (`aerial_in`, ADR-0030, ADR-0133) at
// pixel `px` for record `rec`, weighted by `w` (`max(hit_open, cam_w)` on hits) so sealed rooms
// take zero exterior medium while near `[0.5 m, 96.0 m]` mist, valley fog and shafts come from
// `froxel_in`.
fn media_at_w(px: vec2<i32>, rec: HitRecord, r: Ray, c: vec3<f32>, ex: f32, w: f32) -> vec3<f32> {
    if (!sky_on() || (sky.flags & SKY_AERIAL) == 0u || w <= 0.0) {
        return c;
    }
    let h = sky_altitude(r.o);
    var t_ap = rec.t * sky.voxel_size;
    if (!rec.found) {
        let has_low_media = sky.haze != 1.0 || sky.mist.x > 0.0;
        let reach_m = max(h - sky.mist.z, 0.0) + select(0.0, 4.0 * sky.mist.y, sky.mist.x > 0.0);
        t_ap = select(0.0, min(reach_m / -r.d.z, 32000.0), has_low_media && r.d.z < 0.0 && reach_m > 0.0);
    }
    if (t_ap <= 0.0) {
        return c;
    }
    let brute = (sky.flags & SKY_AERIAL_BRUTE) != 0u;
    let froxel_on = !brute && (params.lighting2 & LIGHTING2_FROXEL) != 0u;
    var ap = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    if (brute) {
        ap = textureLoad(aerial_in, px, 0);
    } else {
        ap = aerial_at(aerial_in, aerial_uv(r.d), aerial_t_handoff(t_ap, froxel_on));
    }
    return c * mix(1.0, ap.a, w) + ap.xyz * (w * ex / sky.view_scale);
}

// A miss under the horizon the far haze takes (HIT_HAZE, ADR-0116), seen along unit `d`: the
// sky at the horizon on the pixel's azimuth, as far as the far limit (`Params::far_seam`'s w)
// through `aerial_in` (which carries both aerial perspective and `> 96 m` shadowed ground mist).
fn far_haze(px: vec2<i32>, r: Ray, ex: f32) -> vec3<f32> {
    let d = r.d;
    let flat = vec2<f32>(d.x, d.y);
    let flat_len2 = dot(flat, flat);
    let hz = select(
        vec3<f32>(1.0, 0.0, 0.0),
        vec3<f32>(flat * inverseSqrt(max(flat_len2, 1e-12)), 0.0),
        flat_len2 > 1e-12,
    );
    let t_m = params.far_seam.w * sky.voxel_size;
    var ap = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    let brute = (sky.flags & SKY_AERIAL_BRUTE) != 0u;
    let froxel_on = !brute && (params.lighting2 & LIGHTING2_FROXEL) != 0u;
    if (brute) {
        ap = textureLoad(aerial_in, px, 0);
    } else if (t_m > 0.0) {
        ap = aerial_at(aerial_in, aerial_uv(d), aerial_t_handoff(t_m, froxel_on));
    }
    var out = sky_radiance(hz) * ex;
    if ((sky.flags & SKY_AERIAL) != 0u) {
        out = out * ap.a + ap.xyz * (ex / sky.view_scale);
    }
    return out;
}

// Depth-gated 3D cumulus compositing over pre-exposed scene radiance `c` at primary hit
// distance `t_scene_m` (metres). Skips foreground surfaces in front of the cloud shell entry,
// rejects quarter-res sky/behind-terrain cloud taps when `is_solid` holds so quarter-res
// silhouettes against sky never bleed onto mountain ridges, and enforces a physical Beer-Lambert
// transmittance floor along `t_scene_m - t_enter` (`Plan 0187 Phase 5`, `Plan 0202`).
fn composite_cumulus_over_scene(
    px: vec2<i32>,
    ray: Ray,
    t_scene_m: f32,
    is_solid: bool,
    c: vec3<f32>,
    ex: f32,
) -> vec3<f32> {
    if (!clouds_cumulus_active() || !sky_on() || (sky.flags & SKY_UNIFORM) != 0u) {
        return c;
    }
    let bounds = cloud_shell_bounds_m(
        sky.camera_alt * 1000.0,
        ray.d.z,
        clouds.shell.z,
        cloud_effective_top_m(),
        sky.bottom_radius,
    );
    let t_enter = max(bounds.x, 0.0);
    if (bounds.y <= bounds.x || t_scene_m <= t_enter + 0.5) {
        return c;
    }
    let c_uv = (vec2<f32>(px) + 0.5) / vec2<f32>(params.size);
    var cum = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    if (!is_solid) {
        cum = cloud_sample_2d_clamped(cloud_frame_in, c_uv);
    } else {
        let dims = vec2<i32>(textureDimensions(cloud_frame_in));
        let p = clamp(c_uv, vec2<f32>(0.0), vec2<f32>(1.0)) * vec2<f32>(dims) - 0.5;
        let i0 = vec2<i32>(floor(p));
        let f = p - floor(p);
        let max_q = dims - vec2<i32>(1);
        let vox_m = froxel_voxel_size_m();
        let max_t_m = t_scene_m + max(t_scene_m * 0.25, 25.0);
        var acc = vec4<f32>(0.0);
        var w_sum = 0.0;
        for (var dy = 0; dy < 2; dy++) {
            let wy = select(1.0 - f.y, f.y, dy == 1);
            for (var dx = 0; dx < 2; dx++) {
                let wx = select(1.0 - f.x, f.x, dx == 1);
                let q = clamp(i0 + vec2<i32>(dx, dy), vec2<i32>(0), max_q);
                let t_q = cloud_quarter_hit_range_m(hit_pos_in, skirt_in, q, vox_m).y;
                if (t_q < 5.0e8 && t_q <= max_t_m) {
                    let w = wx * wy;
                    acc += textureLoad(cloud_frame_in, q, 0) * w;
                    w_sum += w;
                }
            }
        }
        if (w_sum > 1e-4) {
            cum = acc / w_sum;
        }
    }
    let path_in_shell = max(t_scene_m - t_enter, 0.0);
    let t_min = exp(-path_in_shell * clouds.shell.y * 1.15);
    var cum_t = clamp(cum.a, 0.0, 1.0);
    var cum_rgb = max(cum.rgb, vec3<f32>(0.0));
    if (cum_t < t_min && cum_t < 0.9999) {
        let scale = (1.0 - t_min) / max(1.0 - cum_t, 1e-4);
        cum_rgb *= scale;
        cum_t = t_min;
    }
    return c * cum_t + cum_rgb * ex;
}

// Applies distant storm rain curtains and antisolar double rainbow (`ADR-0134`) over pre-exposed
// (`ex`) or unexposed (`ex = 1.0`) radiance `c_in` out to distance `t_m` metres.
fn apply_storm_curtain_and_bow(
    cam_m: vec3<f32>,
    d: vec3<f32>,
    t_m: f32,
    is_hit: bool,
    open_w: f32,
    ex: f32,
    c_in: vec3<f32>,
) -> vec3<f32> {
    var c = c_in;
    let cam_alt_m = sky.camera_alt * 1000.0;
    let key_on = (sky.flags & SKY_KEY) != 0u && sky.key_dir.z > 0.01;
    let key_l = select(
        vec3<f32>(0.0),
        sky.key_e * transmittance(max(cam_alt_m, 100.0), max(sky.key_dir.z, 0.04)),
        key_on,
    );
    if (weather_storm_front_active()) {
        let base_m = select(1500.0, clouds.shell.z, clouds_active());
        let hz_l = sky_radiance(normalize(vec3<f32>(d.x, d.y, max(d.z, 0.02))));
        let curt = weather_rain_curtain(cam_m, cam_alt_m, d, t_m, base_m, sky.key_dir, key_l, hz_l);
        c = c * mix(1.0, curt.a, open_w) + curt.rgb * (ex * open_w);
    }
    if (key_on && weather.curtain_bow.y > 0.001) {
        c += weather_rainbow(cam_m, d, t_m, is_hit, sky.key_dir, key_l) * (ex * open_w);
    }
    return c;
}

// Writes pixel `px`'s colour; returns its meter term in the shaded view, else zero.
fn composite_px(px: vec2<i32>) -> vec4<f32> {
    let hit_info = textureLoad(hit_info_in, px, 0);
    let rec = unpack_hit(textureLoad(hit_pos_in, px, 0), hit_info);
    let view = view_mode();
    if (view == VIEW_STEPS) {
        let layer = textureLoad(layer_in, px, 0);
        textureStore(target_tex, px, vec4<f32>(layer.xyz / 255.0, 1.0));
        return vec4<f32>(0.0);
    }
    if (view == VIEW_HITMASK) {
        textureStore(target_tex, px, vec4<f32>(vec3<f32>(select(0.0, 1.0, rec.found)), 1.0));
        return vec4<f32>(0.0);
    }
    if (rec.found && view == VIEW_NORMALS) {
        textureStore(target_tex, px, vec4<f32>(rec.n * 0.5 + 0.5, 1.0));
        return vec4<f32>(0.0);
    }
    let ray = pixel_ray(vec2<u32>(px));
    var ws = WeatherSurface(1.0, 1.0, 0.0, 0.0, rec.n);
    var hit_alb = vec3<f32>(0.0);
    if (rec.found) {
        ws = resolve_weather_surface(rec, px, ray.d);
        hit_alb = hit_albedo(rec, px, ws);
    }
    if (view == VIEW_ALBEDO) {
        var a = hit_alb;
        if (rec.translucent) {
            let layer = textureLoad(layer_in, px, 0);
            a = layer.xyz + t9e5_unpack(textureLoad(transmit_in, px, 0).x) * a;
        }
        if ((params.flags & FLAG_ANY_MARKS) != 0u) {
            let mk = mark_at(px);
            a = mix(a, mk.xyz, mk.w);
        }
        textureStore(target_tex, px, vec4<f32>(a, 1.0));
        return vec4<f32>(0.0);
    }
    let ex = exposure_now();
    let use_liquid = (params.lighting2 & LIGHTING2_LIQUID) != 0u && view == VIEW_SHADED;
    var l_mul = vec4<f32>(1.0, 1.0, 1.0, -1.0);
    if (use_liquid) {
        l_mul = textureLoad(liquid_mul_in, px, 0);
    }
    let is_liq = use_liquid && l_mul.a >= 0.0;
    let vox_m = froxel_voxel_size_m();
    let skirt_dims = vec2<i32>(textureDimensions(skirt_in));
    let skirt_px = min(px, max(skirt_dims - vec2<i32>(1), vec2<i32>(0)));
    let skirt_val = select(
        vec4<f32>(0.0),
        textureLoad(skirt_in, skirt_px, 0),
        skirt_dims.x > 1 && view == VIEW_SHADED && (params.flags & FLAG_CUTAWAY) == 0u,
    );
    let skirt_hit = skirt_val.a > 0.0;
    let t_skirt_m = skirt_val.a * 1000.0;
    var c = vec3<f32>(0.0);
    var sky_cumulus_done = false;
    var sky_weather_done = false;
    var t_haze_m = 0.0;
    var do_aerial = false;
    var do_froxel = false;
    var froxel_t_m = 0.0;
    var froxel_solid = false;
    var media_rec = rec;
    if (!rec.found && !is_liq && (params.flags & FLAG_CUTAWAY) != 0u) {
        c = CUTAWAY_SKY * ex;
    } else if (!rec.found && !is_liq && skirt_hit) {
        c = skirt_val.rgb;
        t_haze_m = t_skirt_m;
        do_froxel = true;
        froxel_solid = true;
        froxel_t_m = t_skirt_m;
    } else if (!rec.found && !is_liq) {
        var t_miss_m = FROXEL_FAR_M;
        if (sky_on() || night_on()) {
            let d = ray.d;
            if (sky_on()
                && ((hit_info.w & HIT_HAZE) != 0u || far.levels > 0u)
                && d.z < 0.0) {
                c = far_haze(px, ray, ex);
                t_miss_m = max(params.far_seam.w * vox_m, FROXEL_FAR_M);
                t_haze_m = t_miss_m;
            } else {
                var sky_l = sky_radiance(d) + night_body_disc(d);
                if (night_on()) {
                    sky_l += night_sky_at(vec2<u32>(px), d);
                }
                if (clouds_cirrus_active() && sky_on() && (sky.flags & SKY_UNIFORM) == 0u) {
                    let cam_xy_m = ray.o.xy * vox_m;
                    let cam_alt_m = sky.camera_alt * 1000.0;
                    let key_l = select(
                        vec3<f32>(0.0),
                        sky.key_e * transmittance(CIRRUS_ALT_M, sky.key_dir.z),
                        (sky.flags & SKY_KEY) != 0u && sky.key_dir.z > -0.02,
                    );
                    let amb_l = sky_e[5].xyz * (1.0 / PI);
                    let cir = cloud_cirrus_eval(
                        cam_xy_m,
                        cam_alt_m,
                        d,
                        sky.key_dir,
                        key_l,
                        amb_l,
                        sky.bottom_radius,
                    );
                    sky_l = sky_l * cir.a + cir.rgb;
                }
                if (clouds_cumulus_active() && sky_on() && (sky.flags & SKY_UNIFORM) == 0u) {
                    let c_uv = (vec2<f32>(px) + 0.5) / vec2<f32>(params.size);
                    let cum = cloud_sample_2d_clamped(cloud_frame_in, c_uv);
                    sky_l = sky_l * cum.a + cum.rgb;
                    sky_cumulus_done = true;
                }
                if (sky_on() && (sky.flags & SKY_UNIFORM) == 0u
                    && (weather_storm_front_active() || weather.curtain_bow.y > 0.001)) {
                    sky_l = apply_storm_curtain_and_bow(ray.o * vox_m, d, 3350.0, false, 1.0, 1.0, sky_l);
                }
                sky_weather_done = true;
                c = sky_l * ex;
                do_aerial = true;
                if ((params.lighting2 & LIGHTING2_FROXEL_SKY_MISS) == 0u) {
                    let h = sky_altitude(ray.o);
                    let has_low_media = sky.haze != 1.0 || sky.mist.x > 0.0;
                    let reach_m = max(h - sky.mist.z, 0.0)
                        + select(0.0, 4.0 * sky.mist.y, sky.mist.x > 0.0);
                    t_miss_m = select(
                        0.0,
                        min(reach_m / -d.z, FROXEL_FAR_M),
                        sky_on() && has_low_media && d.z < 0.0 && reach_m > 0.0,
                    );
                }
            }
        }
        if (t_miss_m > FROXEL_NEAR_M || weather_haze_sigma_m() > 0.0) {
            do_froxel = true;
            froxel_solid = false;
            froxel_t_m = select(
                t_miss_m,
                max(t_miss_m, min(180.0 / max(abs(ray.d.z), 0.06), 1000.0)),
                weather_haze_sigma_m() > 0.0,
            );
        }
    }
    if (rec.found) {
        let albedo = hit_alb;
        let indirect_mul = select(
            vec3<f32>(1.0),
            clamp(l_mul.xyz, vec3<f32>(0.0), vec3<f32>(1.0)),
            is_liq && rec.under_liquid,
        );
        let irr = irradiance_at(px, indirect_mul);
        if ((params.flags & FLAG_CUTAWAY) == 0u) {
            let roughness = material_roughness(rec.material);
            let metallic = material_metallic(rec.material);
            if (metallic > 0.0 || roughness < 1.0) {
                let v_dir = -ray.d;
                let ndv = max(dot(rec.n, v_dir), 1e-4);
                let f_view = ggx_fresnel_view(albedo, metallic, roughness, ndv);
                let diff_scale = (1.0 - metallic) * (vec3<f32>(1.0) - f_view);
                c = albedo * diff_scale * irr * (1.0 / PI);
                c += textureLoad(spec_in, px, 0).xyz;
                if ((sky.flags & SKY_KEY) != 0u) {
                    let kv = textureLoad(pair_in, px, 0).y;
                    if (kv > 0.0) {
                        let l_dir = sky.key_dir;
                        let ndl = dot(rec.n, l_dir);
                        if (ndl > 0.0) {
                            let alpha_eff = ggx_alpha_eff(
                                roughness,
                                composite_normal_variance(px, rec.n),
                                voxel_output_px(vec2<u32>(px), rec.t),
                            );
                            let e_key = sky.key_e * transmittance(sky_altitude(rec.p), l_dir.z) * (kv * ndl);
                            c += ggx_radiance(rec.n, v_dir, l_dir, albedo, metallic, roughness, alpha_eff, e_key) * ex;
                        }
                    }
                }
            } else {
                c = albedo * irr * (1.0 / PI);
            }
            let e = emission_of(rec.material);
            c += e * ex;
            // Closed-basin puddles (`ADR-0031`, reusing `ADR-0029` exact dielectric Fresnel
            // in `Sky` mode with rain-ripple normals, attenuated by `sky_open^2`).
            if (ws.puddle_mask > 0.0) {
                let p_m = rec.p * vox_m;
                let n_pud = weather_puddle_normal(p_m.xy, weather.wind_wash.w, weather.precip.x);
                let f_pud = weather_dielectric_fresnel(dot(-ray.d, n_pud), 1.0, WEATHER_WATER_IOR);
                var r_dir = reflect(ray.d, n_pud);
                r_dir.z = max(r_dir.z, 0.01);
                r_dir = normalize(r_dir);
                var sky_refl = sky_e[5].xyz * (1.0 / PI);
                if (sky_on()) {
                    sky_refl = sky_radiance(r_dir);
                    if (clouds_cumulus_active() && (sky.flags & SKY_UNIFORM) == 0u) {
                        let c_sky = cloud_sky_sample(cloud_sky_in, r_dir);
                        sky_refl = sky_refl * c_sky.a + c_sky.rgb;
                    }
                }
                let lip_atten = ws.sky_open * ws.sky_open;
                let refl_w = ws.puddle_mask * f_pud;
                c = c * (1.0 - refl_w) + sky_refl * (ex * refl_w * lip_atten);
            }
        } else {
            c = albedo * irr * (1.0 / PI);
        }
        if (!is_liq) {
            do_aerial = true;
            if ((params.flags & FLAG_CUTAWAY) == 0u) {
                do_froxel = true;
                froxel_solid = true;
                froxel_t_m = rec.t * vox_m;
            }
        }
    }
    if (is_liq) {
        let l_add = textureLoad(liquid_add_in, px, 0);
        c = l_add.xyz + l_mul.xyz * c;
        let t_s = l_mul.a;
        var srec = HitRecord();
        srec.found = true;
        srec.axis = 2;
        srec.p = ray.o + ray.d * t_s;
        srec.t = t_s;
        srec.n = vec3<f32>(0.0, 0.0, 1.0);
        media_rec = srec;
        do_aerial = true;
        do_froxel = true;
        froxel_solid = true;
        froxel_t_m = t_s * vox_m;
    }
    let need_curt_open = !sky_weather_done && (params.flags & FLAG_CUTAWAY) == 0u
        && view == VIEW_SHADED && sky_on() && (sky.flags & SKY_UNIFORM) == 0u
        && (weather_storm_front_active() || weather.curtain_bow.y > 0.001);
    var curt_open = 1.0;
    if (do_aerial || do_froxel || need_curt_open) {
        let vi = view_of(vec2<u32>(px));
        let cam_w = smoothstep(0.5, 0.9, select(params.open_cam_0, params.open_cam_1, vi != 0u));
        let need_aerial_open = do_aerial && sky_on() && (sky.flags & SKY_AERIAL) != 0u && media_rec.found;
        let need_haze_open = do_froxel && weather_haze_sigma_m() > 0.0 && media_rec.found;
        var hit_open = 1.0;
        if (need_aerial_open || need_haze_open || (need_curt_open && media_rec.found)) {
            hit_open = hit_open_weight(px, media_rec);
        }
        if (do_aerial) {
            let w_a = select(1.0, max(hit_open, cam_w), media_rec.found);
            c = media_at_w(px, media_rec, ray, c, ex, w_a);
        }
        if (skirt_hit && (rec.found || is_liq) && params.far_seam.w > 0.0) {
            let t_prim_vox = select(rec.t, l_mul.a, is_liq);
            let far_lim_vox = params.far_seam.w;
            let overlap_vox = min(256.0 / vox_m, far_lim_vox * 0.5);
            let band_start = far_lim_vox - overlap_vox;
            if (t_prim_vox > band_start) {
                let t_prim_m = t_prim_vox * vox_m;
                let agree = abs(t_skirt_m - t_prim_m) < max(350.0, 0.25 * t_prim_m);
                let w_skirt = select(
                    smoothstep(far_lim_vox - min(32.0 / vox_m, overlap_vox), far_lim_vox, t_prim_vox),
                    smoothstep(band_start, far_lim_vox, t_prim_vox),
                    agree,
                );
                c = mix(c, skirt_val.rgb, w_skirt);
                froxel_t_m = mix(froxel_t_m, t_skirt_m, w_skirt);
            }
        }
        // Composite scene cumulus BEFORE froxel/weather haze so clouds over mountain ridges get
        // the exact same Koschmieder rain-haze extinction as adjacent sky clouds (`Plan 0202`).
        if (!sky_cumulus_done && (params.flags & FLAG_CUTAWAY) == 0u && view == VIEW_SHADED) {
            let t_scene_m = select(
                select(t_haze_m, froxel_t_m, do_froxel),
                froxel_t_m,
                froxel_solid,
            );
            if (t_scene_m > 0.0) {
                c = composite_cumulus_over_scene(px, ray, t_scene_m, froxel_solid, c, ex);
                sky_cumulus_done = true;
            }
        }
        if (do_froxel) {
            let w_h = select(0.0, select(cam_w, max(hit_open, cam_w), media_rec.found), weather_haze_sigma_m() > 0.0);
            c = apply_froxel_and_weather(px, froxel_t_m, froxel_solid, w_h, c, ex);
        }
        if (need_curt_open) {
            curt_open = select(cam_w, max(hit_open, cam_w), media_rec.found);
        }
    }
    // The far field's `levels` view: L1..L5 tinted red, green, blue, yellow, magenta.
    if (rec.found && !is_liq && (params.flags & FLAG_FAR_LEVELS) != 0u && rec.level > 0u) {
        var tint = vec3<f32>(0.45);
        switch rec.level {
            case 1u: { tint = vec3<f32>(1.0, 0.45, 0.45); }
            case 2u: { tint = vec3<f32>(0.45, 1.0, 0.45); }
            case 3u: { tint = vec3<f32>(0.45, 0.45, 1.0); }
            case 4u: { tint = vec3<f32>(1.0, 1.0, 0.45); }
            default: { tint = vec3<f32>(1.0, 0.45, 1.0); }
        }
        c *= tint;
    }
    if (rec.translucent) {
        let layer = textureLoad(layer_in, px, 0);
        c = layer.xyz * ex + t9e5_unpack(textureLoad(transmit_in, px, 0).x) * c;
    }
    if (need_curt_open && curt_open > 0.0) {
        let t_scene_m = select(select(t_haze_m, froxel_t_m, do_froxel), froxel_t_m, froxel_solid);
        if (t_scene_m > 64.0) {
            c = apply_storm_curtain_and_bow(ray.o * vox_m, ray.d, t_scene_m, true, curt_open, ex, c);
        }
    }
    let meter = meter_of(c / ex, !rec.found && !is_liq && !skirt_hit);
    // Post-meter lightning flash (`ADR-0031`, `ADR-0134`): added strictly after `meter_of` so
    // `meter_tiles` and `AutoExposure` stay bit-identical. Forced sky flashes illuminate open
    // surfaces; 5-stage 3D bolts add localized inverse-square ground-contact `impact` radiance.
    if ((weather.info.x & WEATHER_FLAG_FLASH) != 0u && (params.flags & FLAG_CUTAWAY) == 0u) {
        let flash_rgb = weather.flash.rgb;
        if (any(flash_rgb > vec3<f32>(0.0))) {
            var flash_open = 1.0;
            if (rec.found) {
                flash_open = ws.sky_open;
            } else if (is_liq) {
                let p_liq = ray.o + ray.d * l_mul.a;
                flash_open = weather_fall_sample(p_liq, vec3<f32>(0.0, 0.0, 1.0)).x;
            }
            let flash_term = select(
                flash_rgb * (0.35 * flash_open),
                flash_rgb * (flash_open * max(rec.n.z, 0.25) * (1.0 / PI)),
                rec.found,
            );
            c += flash_term * ex;
        }
        let imp = weather.discharge.y;
        if (imp > 0.001 && rec.found) {
            let p_hit_m = rec.p * vox_m;
            let in_arcs = weather_in_arcs_zone(weather.impact_pos.xyz);
            var imp_gate = ws.sky_open;
            if (in_arcs) {
                imp_gate = select(0.0, 1.0, weather_in_arcs_zone(p_hit_m));
            }
            if (imp_gate > 0.001) {
                let outdoor_bolt = sky_on() && !in_arcs;
                let key_max = select(
                    0.0,
                    max(max(sky.key_e.x, sky.key_e.y), sky.key_e.z)
                        * (0.18 + 0.82 * clamp(sky.key_dir.z, 0.0, 1.0)),
                    outdoor_bolt,
                );
                let flash_scale = 1.0 + key_max * 0.036;
                let dist_m = length(p_hit_m - weather.impact_pos.xyz);
                let local_radius = select(14.0, 85.0, outdoor_bolt);
                let r_local = dist_m / local_radius;
                let atten_local = 1.0 / (1.0 + r_local * r_local);
                let r_broad = dist_m / 950.0;
                let atten_broad = select(0.0, 1.0 / (1.0 + r_broad * r_broad), outdoor_bolt);
                let facing = max(rec.n.z, 0.25);
                let local_gain = select(8.5, 22.0, outdoor_bolt);
                let flash_irr =
                    (local_gain * atten_local + 7.5 * atten_broad) * imp * flash_scale * facing * imp_gate;
                let imp_rgb = hit_alb * (vec3<f32>(0.84, 0.92, 1.0) * (flash_irr * (1.0 / PI)));
                c += imp_rgb * ex;
            }
        }
    }
    c = apply_night_tint_sky(c, ex, ray.d, vec2<u32>(px), !rec.found && !is_liq && !skirt_hit);
    if (!HDR_TARGET) {
        c = display(c);
    }
    if ((params.flags & FLAG_ANY_MARKS) != 0u) {
        let mk = mark_at(px);
        if (HDR_TARGET) {
            if (mk.w > 0.0) {
                c = mix(c, undisplay(mk.xyz), mk.w);
            }
        } else {
            c = mix(c, mk.xyz, mk.w);
        }
    }
    if (HDR_TARGET) {
        c = clamp(c, vec3<f32>(0.0), vec3<f32>(65504.0));
    }
    textureStore(target_tex, px, vec4<f32>(c, 1.0));
    return meter;
}
