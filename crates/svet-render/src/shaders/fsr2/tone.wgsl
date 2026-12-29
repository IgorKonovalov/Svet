// The FSR 2 tone pass (ours, ADR-0034), dispatched with sharpening off or the upscaler bypassed
// (with sharpening on, rcas.wgsl ends in the same arithmetic): FSR 2's output, linear radiance at the output size
// pre-exposed by the frame's exposure (ADR-0033), tone mapped and display-encoded into the
// frame's rgba8 image, one invocation per output pixel. The same arithmetic as composite.wgsl's
// `display`, applied after the upscaler instead of before it. Compiled after common.wgsl, whose
// parameters (the tone-map flag, the view and `params.output_size`) it uses.
//
// Bindings, group 2:
//   0  texture_2d<f32>   tone_in    FSR 2's output (rgb), or with the upscaler bypassed the
//                                   composite's linear colour (equal sizes)
//   1  storage texture   tone_out   rgba8unorm: the frame's image
//
// With `params.dither` the shaded view takes a static blue-noise dither of one level
// (common.wgsl's `blue_noise`, tiled; no frame index, so a still image holds still).
//
// Every view but the shaded one reaches the upscaler already in display values and is stored
// as it comes, clamped to [0, 1].

@group(2) @binding(0) var tone_in: texture_2d<f32>;
@group(2) @binding(1) var tone_out: texture_storage_2d<rgba8unorm, write>;

// composite.wgsl's `display`: the colour is pre-exposed already (`tone_map.wgsl`).
fn tone_display(c: vec3<f32>) -> vec3<f32> {
    return tone_map_display(
        c,
        (params.lighting & LIGHTING_IDENTITY_TONE_MAP) != 0u,
        (params.lighting & LIGHTING_HUE_TONE) != 0u,
    );
}

@compute @workgroup_size(8, 8, 1)
fn tone(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.output_size.x || gid.y >= params.output_size.y) {
        return;
    }
    let px = vec2<i32>(gid.xy);
    let c = textureLoad(tone_in, px, 0).xyz;
    var out = clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
    if (view_mode() == VIEW_SHADED) {
        out = tone_display(c);
        if (params.dither != 0u) {
            // A static dither of one level: the blue-noise texel at the pixel, centred.
            let n = textureLoad(blue_noise, px % vec2<i32>(128), 0).x;
            out = clamp(out + (n - 0.5) / 255.0, vec3<f32>(0.0), vec3<f32>(1.0));
        }
    }
    textureStore(tone_out, px, vec4<f32>(out, 1.0));
}
