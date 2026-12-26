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
fn irradiance_at(q: vec2<i32>) -> vec3<f32> {
    let v = textureLoad(irradiance_in, q, 0);
    var e = v.xyz;
    if ((params.lighting & LIGHTING_FILTER_OFF) != 0u || v.w < 0.0) {
        e += textureLoad(direct_acc_in, q, 0).xyz;
        let rec = unpack_hit(textureLoad(hit_pos_in, q, 0), textureLoad(hit_info_in, q, 0));
        e += sky_pair_term_for(sky_e, textureLoad(pair_in, q, 0).x, textureLoad(vis_in, q, 0).a, rec.n, rec.entity) * light_ramp_far(rec);
    }
    if ((params.lighting & LIGHTING_INDIRECT) != 0u) {
        e += textureLoad(indirect_in, q, 0).xyz * exposure_now();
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
    if (far.levels > 3u) {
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

// The albedo of hit `rec` at pixel `px`: its material row's, times the colour layers
// (color.wgsl) at the voxel behind the hit's entry face where `color_on` finds one, the grain
// faded by the voxel's size on screen in output pixels. An entity hit keeps its row's albedo.
fn hit_albedo(rec: HitRecord, px: vec2<i32>) -> vec3<f32> {
    let base = materials[rec.material * 4u].xyz;
    if (rec.entity || !color_on(rec.material)) {
        return base;
    }
    let nf = shadow_normal_of(rec, pixel_ray(vec2<u32>(px)).d);
    return colored_albedo(
        base,
        rec.material,
        store_voxel(rec.p, nf),
        rec.p,
        nf,
        voxel_output_px(vec2<u32>(px), rec.t),
        rec.t,
    );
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

// The media section (ADR-0030): pre-exposed radiance `c` under exposure `ex`, seen from
// altitude `h_m` metres along unit direction `d` at `t_m` metres, under the media between it
// and the camera, applied far to near, each as `c T + S`: the aerial perspective with the
// haze in it, `ap` (`aerial_at`'s texel), with SKY_AERIAL, then the ground mist. The clouds'
// term at their depth joins after the mist, and a local medium's (fog, dust, smoke) after the
// clouds'. Nothing blends toward what lies behind `c`. Weight `w` (`open_weight`) scales each
// medium whole, its light and its extinction: 0 leaves `c`, 1 is the open air's.
fn media(c: vec3<f32>, ap: vec4<f32>, h_m: f32, d: vec3<f32>, t_m: f32, ex: f32, w: f32) -> vec3<f32> {
    var o = c;
    if ((sky.flags & SKY_AERIAL) != 0u) {
        o = o * mix(1.0, ap.a, w) + ap.xyz * (w * ex / sky.view_scale);
    }
    if (sky.mist.x > 0.0) {
        let tr = mix(1.0, exp(-mist_depth(h_m, d.z, t_m)), w);
        let u = h_m - sky.mist.z + min(d.z * t_m, 0.0);
        o = o * tr + (1.0 - tr) * mist_light(sky.mist.z + max(u, 0.0), d) * ex;
    }
    return o;
}

// The light the mist at altitude `h_m` metres scatters toward the camera along `d`, per unit
// of its optical depth (albedo one), not pre-exposed: the sky's mean radiance over the upper
// hemisphere (`E_sky` up over pi), and the key light through the atmosphere and the mist's
// own slant depth toward it, by Henyey-Greenstein at the mist's g. No terrain shadows it.
fn mist_sun_only(h_m: f32, d: vec3<f32>) -> vec3<f32> {
    if ((sky.flags & SKY_KEY) == 0u) {
        return vec3<f32>(0.0);
    }
    let l = sky.key_dir;
    let g = sky.mist.w;
    let k = 1.0 + g * g - 2.0 * g * dot(d, l);
    let phase = (1.0 - g * g) / (4.0 * PI * k * sqrt(k));
    let slant = exp(-mist_depth(h_m, l.z, MIST_FAR_M));
    return sky.key_e * transmittance(h_m, l.z) * slant * phase;
}

fn mist_light(h_m: f32, d: vec3<f32>) -> vec3<f32> {
    return sky_e[5].xyz / PI + mist_sun_only(h_m, d);
}

// Column shadow gate for ground-mist direct sun scatter beyond `SHAFT_MAX_M` (`64 m`), stopping
// sunset forward-scatter bloom onto shadowed walls/cliffs past the near shaft march range.
fn far_mist_sun_gate(r: Ray, rec: HitRecord, max_v: f32) -> f32 {
    if (!rec.found || sky.key_dir.z <= 0.0) {
        return select(0.0, 1.0, sky.key_dir.z > 0.0);
    }
    let t_far = min(rec.t, 4000.0);
    let p_mid = r.o + r.d * (0.5 * (max_v + t_far));
    let denom = dot(sky.key_dir, rec.n);
    if (denom < -0.05) {
        let u_plane = dot(rec.p - p_mid, rec.n) / denom;
        if (u_plane > 0.0 && u_plane < 2000.0) {
            let q = p_mid + sky.key_dir * (u_plane + 2.0);
            let top = column_top_if_loaded(q);
            if (top != COLUMN_NONE_I && f32(top) + 1.0 > q.z) {
                return 0.0;
            }
        }
    }
    let dists = array<f32, 3>(32.0, 128.0, 512.0);
    for (var i = 0; i < 3; i++) {
        let q = p_mid + sky.key_dir * dists[i];
        let top = column_top_if_loaded(q);
        if (top != COLUMN_NONE_I && f32(top) + 1.0 > q.z) {
            return 0.0;
        }
    }
    return 1.0;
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
        (vec2<f32>(px) + 0.5 - vec2<f32>(v.rect.xy)) / rect_sz,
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
                vec2<i32>(floor(vec2<f32>(v.rect.xy) + q_uv * rect_sz)),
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

// The foot of the hit's ramp in `hit_open_weight`: a hit whose sky share is at or under it
// takes no medium of its own; an open wall (about 0.5) reaches the top, 4 OPEN_X0.
const OPEN_X0: f32 = 0.125;

// Exact mip-5 max-height fast-accept over the 23-voxel padded footprint `[raw - 23, raw + 23]`
// around `q.xy`: returns `true` only when every `column_top` texel in the footprint is
// mathematically guaranteed `<= q.z - 1` (100% bit-identical to testing every mip-0 tap in
// `hit_open_weight` / `wide_open_air`, Plan 0190 Phase 2).
fn footprint_all_above_mip5(q: vec3<f32>) -> bool {
    let raw = vec2<i32>(floor(q.xy));
    let q_min = raw - vec2<i32>(23);
    let q_max = raw + vec2<i32>(23);
    let lo = params.window_min.xy * 64;
    let hi = (params.window_min.xy + params.window_size.xy) * 64 - vec2<i32>(1);
    if (all(q_min >= lo) && all(q_max <= hi)) {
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
        return q.z >= f32(mx + 1);
    }
    if ((q_max.x < lo.x || q_min.x > hi.x || q_max.y < lo.y || q_min.y > hi.y)
        && far.levels > 0u && far.window > 0) {
        let fw = far.window;
        let fw2 = vec2<i32>(fw);
        for (var k = 1u; k <= far.levels; k++) {
            let s = 6u + k;
            let cmin = clip_min(k).xy;
            let k_lo = vec2<i32>(cmin.x << s, cmin.y << s);
            let k_hi = vec2<i32>((cmin.x + fw) << s, (cmin.y + fw) << s) - vec2<i32>(1);
            if (all(q_min >= k_lo) && all(q_max <= k_hi)) {
                let c_lo = vec2<i32>(q_min.x >> s, q_min.y >> s);
                let c_hi = vec2<i32>(q_max.x >> s, q_max.y >> s);
                let m = clip_min_mod(k).xy;
                var mx = COLUMN_NONE_I;
                for (var cy = c_lo.y; cy <= c_hi.y; cy++) {
                    for (var cx = c_lo.x; cx <= c_hi.x; cx++) {
                        let tile = wrap_rel2(vec2<i32>(cx, cy) - cmin, m, fw2);
                        mx = max(mx, textureLoad(level_columns, tile, i32(k - 1u), 5).x);
                    }
                }
                return q.z >= f32(mx + 1);
            }
            if (q_max.x >= k_lo.x && q_min.x <= k_hi.x && q_max.y >= k_lo.y && q_min.y <= k_hi.y) {
                return false;
            }
        }
        return q.z >= f32(COLUMN_NONE_I + 1);
    }
    return false;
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
        if (!above_column(hit_air)) {
            return 0.0;
        }
        let s0 = select(0.0, 1.0, above_column(hit_air + vec3<f32>(22.0, 0.0, 22.0)));
        let s1 = select(0.0, 1.0, above_column(hit_air + vec3<f32>(-22.0, 0.0, 22.0)));
        let s2 = select(0.0, 1.0, above_column(hit_air + vec3<f32>(0.0, 22.0, 22.0)));
        let s3 = select(0.0, 1.0, above_column(hit_air + vec3<f32>(0.0, -22.0, 22.0)));
        surround = smoothstep(0.5, 0.75, 0.25 * (s0 + s1 + s2 + s3));
        if (surround <= 0.0) {
            return 0.0;
        }
    }
    var x = 1.0;
    let pair = textureLoad(pair_in, px, 0);
    x = select(x, pair.x, pair.a > 0.0);
    return surround * smoothstep(OPEN_X0, 4.0 * OPEN_X0, x);
}

// Whether world point `q` sits in wide outdoor air rather than under a roof or narrow
// skylight/oculus shaft: `q` itself is above its column top and at least three of its four
// cardinal upward 45-degree arms are open at both midpoint (`+-11, +11`) and endpoint
// (`+-22, +22`). Testing each arm's midpoint prevents a probe from leaping across a 20-voxel
// curtain wall while preserving full open air up to walls and rejecting narrow roof oculi
// (radius <= 20).
fn wide_open_air(q: vec3<f32>) -> bool {
    if (footprint_all_above_mip5(q)) {
        return true;
    }
    if (!above_column(q)) {
        return false;
    }
    var open = 0u;
    for (var i = 0u; i < 4u; i++) {
        let s = select(-1.0, 1.0, (i & 1u) == 0u);
        let d = select(vec2<f32>(0.0, s), vec2<f32>(s, 0.0), i < 2u);
        if (above_column(q + vec3<f32>(d * 11.0, 11.0))
            && above_column(q + vec3<f32>(d * 22.0, 22.0))) {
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

// Integrated wide-open outdoor air length (in voxels) along `o + d * s` for `s` in `0 .. t_max`:
// fixed 16-voxel steps across `0 .. min(t_max, 512.0)` (at most 32 intervals) plus 8 intervals
// over `(512.0, t_max]` when `t_max > 512.0`, bisecting 4 times on every open/covered
// transition so portal/courtyard spans stay monotonic and independent of distant interior hit
// depth `t_max`. One shared `wide_open_air` call site inside a single dynamic loop keeps the
// compiled SPIR-V small so pipeline builds stay fast and register pressure stays low.
fn wide_open_span(o: vec3<f32>, d: vec3<f32>, t_max: f32) -> f32 {
    if (t_max <= 0.0) {
        return 0.0;
    }
    let near_end = min(t_max, 512.0);
    let near_steps = u32(ceil(near_end / 16.0));
    let total_steps = near_steps + select(0u, 8u, t_max > 512.0);
    let far_ds = max(t_max - 512.0, 0.0) / 8.0;

    var total = 0.0;
    var prev_s = 0.0;
    var prev_o = false;
    var have_prev = false;
    var step = 0u;
    var bi_left = 0u;
    var bi_lo = 0.0;
    var bi_hi = 0.0;
    var bi_end = 0.0;
    var bi_end_o = false;

    while (step <= total_steps || bi_left > 0u) {
        var probe_s = 0.0;
        if (bi_left > 0u) {
            probe_s = 0.5 * (bi_lo + bi_hi);
        } else if (step == 0u) {
            probe_s = 0.0;
        } else if (step <= near_steps) {
            probe_s = min(f32(step) * 16.0, near_end);
        } else {
            probe_s = 512.0 + f32(step - near_steps) * far_ds;
        }
        let cur_o = wide_open_air(o + d * probe_s);
        if (bi_left > 0u) {
            if (cur_o == prev_o) {
                bi_lo = probe_s;
            } else {
                bi_hi = probe_s;
            }
            bi_left -= 1u;
            if (bi_left == 0u) {
                let trans = 0.5 * (bi_lo + bi_hi);
                total += select(bi_end - trans, trans - prev_s, prev_o);
                prev_s = bi_end;
                prev_o = bi_end_o;
            }
        } else if (!have_prev) {
            prev_s = probe_s;
            prev_o = cur_o;
            have_prev = true;
            step = 1u;
        } else {
            if (cur_o == prev_o) {
                if (prev_o) {
                    total += probe_s - prev_s;
                }
                prev_s = probe_s;
                prev_o = cur_o;
            } else {
                bi_lo = prev_s;
                bi_hi = probe_s;
                bi_end = probe_s;
                bi_end_o = cur_o;
                bi_left = 4u;
            }
            step += 1u;
        }
    }
    return total;
}

// The media section ([`media`]) at pixel `px` for its record `rec` under the aerial setting
// (SKY_AERIAL; off, the mist goes with the haze): ambient/far aerial and mist weighted by
// `max(hit_open, cam_w)` (clamped to the integrated wide-open outdoor air span along `0 .. rec.t`
// when either endpoint lies under cover), plus near 3D-shadowed volumetric shafts (`shaft_in`,
// active wherever a real sunbeam enters an opening).
fn media_at(px: vec2<i32>, rec: HitRecord, r: Ray, c: vec3<f32>, ex: f32) -> vec3<f32> {
    if (!sky_on() || (sky.flags & SKY_AERIAL) == 0u) {
        return c;
    }
    let vi = view_of(vec2<u32>(px));
    let cam_w = smoothstep(0.5, 0.9, select(params.open_cam_0, params.open_cam_1, vi != 0u));
    let hit_open = hit_open_weight(px, rec);
    var w = select(1.0, max(hit_open, cam_w), rec.found);
    let h = sky_altitude(r.o);
    var t_ap = rec.t * sky.voxel_size;
    var t = t_ap;
    if (!rec.found) {
        t = MIST_FAR_M;
        t_ap = select(0.0, (h - sky.mist.z) / -r.d.z, sky.haze != 1.0 && r.d.z < 0.0 && h > sky.mist.z);
    }
    let brute = (sky.flags & SKY_AERIAL_BRUTE) != 0u;
    let froxel_on = !brute
        && (params.lighting2 & LIGHTING2_FROXEL) != 0u
        && (sky.flags & SKY_KEY) != 0u
        && (rec.found || (t_ap > 0.0 && r.d.z < 0.0));
    let near_vox = FROXEL_FAR_M / max(sky.voxel_size, 1e-4);
    // When either endpoint lies under cover (`hit_open < 1` or `cam_w < 1`), integrate the
    // wide-open outdoor air length along `0 .. rec.t` with fixed near steps and bisected
    // transitions (`wide_open_span`): closed rooms and narrow roof oculi read 0, multi-wall
    // portals keep depth-independent smooth mist, and cameras under forest canopies keep
    // continuous valley mist across tree crowns and shaded trunks (Plan 0155 Phase 6).
    if (rec.found && (hit_open < 1.0 || cam_w < 1.0)) {
        let open_vox = wide_open_span(r.o, r.d, rec.t);
        let t_eff = open_vox * sky.voxel_size;
        t = t_eff;
        t_ap = t_eff;
        if (open_vox > 0.0) {
            w = 1.0;
        }
    }
    if (w <= 0.0) {
        return c;
    }
    var o = c;
    if (w > 0.0 && t_ap > 0.0) {
        var ap = vec4<f32>(0.0, 0.0, 0.0, 1.0);
        if (brute) {
            ap = textureLoad(aerial_in, px, 0);
        } else {
            ap = aerial_at(aerial_in, aerial_uv(r.d), t_ap);
        }
        o = o * mix(1.0, ap.a, w) + ap.xyz * (w * ex / sky.view_scale);
    }
    if (w > 0.0 && t > 0.0 && sky.mist.x > 0.0) {
        let tr = mix(1.0, exp(-mist_depth(h, r.d.z, t)), w);
        let u = h - sky.mist.z + min(r.d.z * t, 0.0);
        if (froxel_on) {
            o = o * tr + (1.0 - tr) * (sky_e[5].xyz / PI) * ex;
            if (t > FROXEL_FAR_M) {
                let tr_near = mix(1.0, exp(-mist_depth(h, r.d.z, FROXEL_FAR_M)), w);
                let far_gate = far_mist_sun_gate(r, rec, near_vox);
                if (far_gate > 0.0) {
                    o += max(tr_near - tr, 0.0) * mist_sun_only(sky.mist.z + max(u, 0.0), r.d) * (far_gate * ex);
                }
            }
        } else {
            o = o * tr + (1.0 - tr) * mist_light(sky.mist.z + max(u, 0.0), r.d) * ex;
        }
    }
    return o;
}

// A miss under the horizon the far haze takes (HIT_HAZE, ADR-0116), seen along unit `d`: the
// sky at the horizon on the pixel's azimuth, as far as the far limit (`Params::far_seam`'s w)
// through the media there (`media`, the open air's weight), the aerial term read from the volume
// at the pixel's own direction. Distance where the coarsest level has not yet arrived.
fn far_haze(px: vec2<i32>, r: Ray, ex: f32) -> vec3<f32> {
    let d = r.d;
    let flat = vec2<f32>(d.x, d.y);
    let flat_len2 = dot(flat, flat);
    let hz = select(
        vec3<f32>(1.0, 0.0, 0.0),
        vec3<f32>(flat * inverseSqrt(max(flat_len2, 1e-12)), 0.0),
        flat_len2 > 1e-12,
    );
    let h_m = sky_altitude(r.o);
    let t_m = params.far_seam.w * sky.voxel_size;
    var ap = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    let brute = (sky.flags & SKY_AERIAL_BRUTE) != 0u;
    let froxel_on = !brute && (params.lighting2 & LIGHTING2_FROXEL) != 0u && (sky.flags & SKY_KEY) != 0u;
    if (brute) {
        ap = textureLoad(aerial_in, px, 0);
    } else if (t_m > 0.0) {
        ap = aerial_at(aerial_in, aerial_uv(d), t_m);
    }
    var out = sky_radiance(hz) * ex;
    if ((sky.flags & SKY_AERIAL) != 0u) {
        out = out * ap.a + ap.xyz * (ex / sky.view_scale);
    }
    if (sky.mist.x > 0.0) {
        let tr = exp(-mist_depth(h_m, d.z, t_m));
        let u = h_m - sky.mist.z + min(d.z * t_m, 0.0);
        if (froxel_on && t_m > 0.0) {
            out = out * tr + (1.0 - tr) * (sky_e[5].xyz / PI) * ex;
            if (t_m > FROXEL_FAR_M) {
                let tr_near = exp(-mist_depth(h_m, d.z, FROXEL_FAR_M));
                out += max(tr_near - tr, 0.0) * mist_sun_only(sky.mist.z + max(u, 0.0), d) * ex;
            }
        } else {
            out = out * tr + (1.0 - tr) * mist_light(sky.mist.z + max(u, 0.0), d) * ex;
        }
    }
    return out;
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
    if (view == VIEW_ALBEDO) {
        var a = vec3<f32>(0.0);
        if (rec.found) {
            a = hit_albedo(rec, px);
        }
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
    let ray = pixel_ray(vec2<u32>(px));
    let vox_m = froxel_voxel_size_m();
    var c = vec3<f32>(0.0);
    if (!rec.found && !is_liq && (params.flags & FLAG_CUTAWAY) != 0u) {
        c = CUTAWAY_SKY * ex;
    } else if (!rec.found && !is_liq) {
        var t_miss_m = FROXEL_FAR_M;
        if (sky_on() || night_on()) {
            let d = ray.d;
            if (sky_on()
                && ((hit_info.w & HIT_HAZE) != 0u || far.levels > 0u)
                && d.z < 0.0) {
                c = far_haze(px, ray, ex);
                t_miss_m = max(params.far_seam.w * vox_m, FROXEL_FAR_M);
            } else {
                var sky_l = sky_radiance(d) + night_body_disc(d);
                if (night_on()) {
                    sky_l += night_sky_at(vec2<u32>(px), d);
                }
                c = media_at(px, rec, ray, sky_l * ex, ex);
                if ((params.lighting2 & LIGHTING2_FROXEL_SKY_MISS) == 0u) {
                    let h = sky_altitude(ray.o);
                    t_miss_m = select(
                        0.0,
                        (h - sky.mist.z) / -d.z,
                        sky_on() && sky.haze != 1.0 && d.z < 0.0 && h > sky.mist.z,
                    );
                }
            }
        }
        if (t_miss_m > FROXEL_NEAR_M) {
            c = apply_froxel(px, t_miss_m, false, c);
        }
    }
    if (rec.found) {
        if (view == VIEW_NORMALS) {
            textureStore(target_tex, px, vec4<f32>(rec.n * 0.5 + 0.5, 1.0));
            return vec4<f32>(0.0);
        }
        let albedo = hit_albedo(rec, px);
        if ((params.flags & FLAG_CUTAWAY) == 0u) {
            let roughness = material_roughness(rec.material);
            let metallic = material_metallic(rec.material);
            if (metallic > 0.0 || roughness < 1.0) {
                let v_dir = -ray.d;
                let ndv = max(dot(rec.n, v_dir), 1e-4);
                let f_view = ggx_fresnel_view(albedo, metallic, roughness, ndv);
                let diff_scale = (1.0 - metallic) * (vec3<f32>(1.0) - f_view);
                c = albedo * diff_scale * irradiance_at(px) * (1.0 / PI);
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
                c = albedo * irradiance_at(px) * (1.0 / PI);
            }
            let e = emission_of(rec.material);
            c += e * ex;
        } else {
            c = albedo * irradiance_at(px) * (1.0 / PI);
        }
        if (!is_liq) {
            c = media_at(px, rec, ray, c, ex);
            if ((params.flags & FLAG_CUTAWAY) == 0u) {
                c = apply_froxel(px, rec.t * vox_m, true, c);
            }
        }
        // The far field's `levels` view: levels 1, 2 and 3 tinted red, green and blue.
        if ((params.flags & FLAG_FAR_LEVELS) != 0u && rec.level > 0u) {
            c *= select(vec3<f32>(0.45), vec3<f32>(1.0), vec3<u32>(1u, 2u, 3u) == vec3<u32>(rec.level));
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
        c = media_at(px, srec, ray, c, ex);
        c = apply_froxel(px, t_s * vox_m, true, c);
    }
    if (rec.translucent) {
        let layer = textureLoad(layer_in, px, 0);
        c = layer.xyz * ex + t9e5_unpack(textureLoad(transmit_in, px, 0).x) * c;
    }
    let meter = meter_of(c / ex, !rec.found && !is_liq);
    c = apply_night_tint(c, ex);
    if (HDR_TARGET) {
        if ((params.flags & FLAG_ANY_MARKS) != 0u) {
            let mk = mark_at(px);
            if (mk.w > 0.0) {
                c = mix(c, undisplay(mk.xyz), mk.w);
            }
        }
        c = clamp(c, vec3<f32>(0.0), vec3<f32>(65504.0));
    } else {
        c = display(c);
        if ((params.flags & FLAG_ANY_MARKS) != 0u) {
            let mk = mark_at(px);
            c = mix(c, mk.xyz, mk.w);
        }
    }
    textureStore(target_tex, px, vec4<f32>(c, 1.0));
    return meter;
}
