// FSR 2.2.1's compute-luminance-pyramid pass, ported to WGSL (ADR-0034) from tag v2.2.1 of
// GPUOpen-Effects/FidelityFX-FSR2: `ffx_fsr2_compute_luminance_pyramid_pass.glsl`,
// `ffx_fsr2_compute_luminance_pyramid.h` and the LDS path of `ffx_spd.h`
// (SPD_NO_WAVE_OPERATIONS). Compiled after common.wgsl, which carries AMD's notice.
//
// Single dispatch: `spd_mips` (one workgroup of 256 per 64 x 64 render pixels) reduces the log
// luminance through mip 4 (`cb.luma_mip_level`) of a pyramid whose mip 0 is half the render
// size and stores the shading-change mip (`mip_change_out`). The engine owns exposure, so FSR
// 2's unused tail reduction and auto-exposure output are omitted (Plan 0149 Phase 4). Only the
// red channel of SPD's intermediate is kept: the pyramid is single-channel.
//
// Bindings, group 1:
//   0  texture_2d<f32>   color_in        the composite's linear colour (render size)
//   1  storage texture   mip_change_out  r32float: the shading-change mip

@group(1) @binding(0) var color_in: texture_2d<f32>;
@group(1) @binding(1) var mip_change_out: texture_storage_2d<r32float, write>;

var<workgroup> spd_intermediate: array<array<f32, 16>, 16>;

// ffxRemapForWaveReduction: a 64-lane index to 8 x 8.
fn remap_for_wave_reduction(a: u32) -> vec2<u32> {
    return vec2<u32>(insertBits(extractBits(a, 2u, 3u), a, 0u, 1u), insertBits(extractBits(a, 3u, 3u), extractBits(a, 1u, 2u), 0u, 2u));
}

// SpdLoadSourceImage: the log luminance of the render pixel at `tex`, 0 off screen.
fn spd_load_source_image(tex: vec2<i32>) -> f32 {
    var uv = (vec2<f32>(tex) + 0.5 + cb.jitter) / render_size_f();
    uv = clamp_uv(uv, render_size(), cb.input_color_size);
    var rgb = bilinear(color_in, uv).rgb;
    rgb /= cb.pre_exposure;
    let log_luma = log(max(FSR2_EPSILON, rgb_to_luma(rgb)));
    return select(0.0, log_luma, all(tex < render_size()));
}

// SpdStore: mip `index` at `pix`, kept for the shading-change mip.
fn spd_store(pix: vec2<i32>, v: f32, index: u32) {
    if (i32(index) == cb.luma_mip_level && all(pix < vec2<i32>(textureDimensions(mip_change_out)))) {
        textureStore(mip_change_out, pix, vec4<f32>(v, 0.0, 0.0, 0.0));
    }
}

// SpdReduceLoadSourceImage (no linear sampler): the mean of the 2 x 2 at `base`.
fn spd_reduce_load_source_image(base: vec2<i32>) -> f32 {
    let v0 = spd_load_source_image(base);
    let v1 = spd_load_source_image(base + vec2<i32>(0, 1));
    let v2 = spd_load_source_image(base + vec2<i32>(1, 0));
    let v3 = spd_load_source_image(base + vec2<i32>(1, 1));
    return (v0 + v1 + v2 + v3) * 0.25;
}

fn spd_reduce_intermediate(i0: vec2<u32>, i1: vec2<u32>, i2: vec2<u32>, i3: vec2<u32>) -> f32 {
    let v0 = spd_intermediate[i0.x][i0.y];
    let v1 = spd_intermediate[i1.x][i1.y];
    let v2 = spd_intermediate[i2.x][i2.y];
    let v3 = spd_intermediate[i3.x][i3.y];
    return (v0 + v1 + v2 + v3) * 0.25;
}

@compute @workgroup_size(256, 1, 1)
fn spd_mips(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) li: u32) {
    let mips = cb.spd_mips;
    let sub = remap_for_wave_reduction(li % 64u);
    let x = sub.x + 8u * ((li >> 6u) % 2u);
    let y = sub.y + 8u * (li >> 7u);
    let w = wg.xy;

    // SpdDownsampleMips_0_1_LDS.
    var v: array<f32, 4>;
    v[0] = spd_reduce_load_source_image(vec2<i32>(w * 64u) + vec2<i32>(vec2<u32>(x * 2u, y * 2u)));
    spd_store(vec2<i32>(w * 32u) + vec2<i32>(vec2<u32>(x, y)), v[0], 0u);
    v[1] = spd_reduce_load_source_image(vec2<i32>(w * 64u) + vec2<i32>(vec2<u32>(x * 2u + 32u, y * 2u)));
    spd_store(vec2<i32>(w * 32u) + vec2<i32>(vec2<u32>(x + 16u, y)), v[1], 0u);
    v[2] = spd_reduce_load_source_image(vec2<i32>(w * 64u) + vec2<i32>(vec2<u32>(x * 2u, y * 2u + 32u)));
    spd_store(vec2<i32>(w * 32u) + vec2<i32>(vec2<u32>(x, y + 16u)), v[2], 0u);
    v[3] = spd_reduce_load_source_image(vec2<i32>(w * 64u) + vec2<i32>(vec2<u32>(x * 2u + 32u, y * 2u + 32u)));
    spd_store(vec2<i32>(w * 32u) + vec2<i32>(vec2<u32>(x + 16u, y + 16u)), v[3], 0u);
    if (mips <= 1u) {
        return;
    }
    for (var i = 0u; i < 4u; i++) {
        spd_intermediate[x][y] = v[i];
        workgroupBarrier();
        if (li < 64u) {
            v[i] = spd_reduce_intermediate(vec2<u32>(x * 2u, y * 2u), vec2<u32>(x * 2u + 1u, y * 2u), vec2<u32>(x * 2u, y * 2u + 1u), vec2<u32>(x * 2u + 1u, y * 2u + 1u));
            spd_store(vec2<i32>(w * 16u) + vec2<i32>(vec2<u32>(x + (i % 2u) * 8u, y + (i / 2u) * 8u)), v[i], 1u);
        }
        workgroupBarrier();
    }
    if (li < 64u) {
        spd_intermediate[x][y] = v[0];
        spd_intermediate[x + 8u][y] = v[1];
        spd_intermediate[x][y + 8u] = v[2];
        spd_intermediate[x + 8u][y + 8u] = v[3];
    }

    // SpdDownsampleNextFour from mip 2.
    if (mips <= 2u) {
        return;
    }
    workgroupBarrier();
    // SpdDownsampleMip_2.
    if (li < 64u) {
        let m = spd_reduce_intermediate(vec2<u32>(x * 2u, y * 2u), vec2<u32>(x * 2u + 1u, y * 2u), vec2<u32>(x * 2u, y * 2u + 1u), vec2<u32>(x * 2u + 1u, y * 2u + 1u));
        spd_store(vec2<i32>(w * 8u) + vec2<i32>(vec2<u32>(x, y)), m, 2u);
        spd_intermediate[x * 2u + y % 2u][y * 2u] = m;
    }
    if (mips <= 3u) {
        return;
    }
    workgroupBarrier();
    // SpdDownsampleMip_3.
    if (li < 16u) {
        let m = spd_reduce_intermediate(vec2<u32>(x * 4u, y * 4u), vec2<u32>(x * 4u + 2u, y * 4u), vec2<u32>(x * 4u + 1u, y * 4u + 2u), vec2<u32>(x * 4u + 3u, y * 4u + 2u));
        spd_store(vec2<i32>(w * 4u) + vec2<i32>(vec2<u32>(x, y)), m, 3u);
        spd_intermediate[x * 4u + y][y * 4u] = m;
    }
    if (mips <= 4u) {
        return;
    }
    workgroupBarrier();
    // SpdDownsampleMip_4.
    if (li < 4u) {
        let m = spd_reduce_intermediate(vec2<u32>(x * 8u + y * 2u, y * 8u), vec2<u32>(x * 8u + 4u + y * 2u, y * 8u), vec2<u32>(x * 8u + 1u + y * 2u, y * 8u + 4u), vec2<u32>(x * 8u + 5u + y * 2u, y * 8u + 4u));
        spd_store(vec2<i32>(w * 2u) + vec2<i32>(vec2<u32>(x, y)), m, 4u);
    }
}
