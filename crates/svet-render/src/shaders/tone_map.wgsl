// Shared hue-preserving display tone-mapping operator (Plan 0167), shared identically across
// `composite.wgsl`, `fsr2/tone.wgsl`, `fsr2/rcas.wgsl`, `lightning.wgsl`, `precip.wgsl`,
// `rubble_draw.wgsl` and `thermal_draw.wgsl`. Pure functions with no bindings of their own.

// Scalar Narkowicz (2015) ACES filmic curve, clamped to [0, 1].
fn tone_map_aces_scalar(v: f32) -> f32 {
    let x = max(v, 0.0);
    return clamp((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14), 0.0, 1.0);
}

// Hue-preserving luminance-shoulder tone map (Plan 0167): evaluates `tone_map_aces_scalar` on
// the peak channel `m = max(R, G, B)` so neutral greys follow the scalar ACES curve identically
// and shadows/midtones keep exact chromaticity, then smoothly desaturates highlights (`m > 0.85`)
// along the constant-hue line toward white `(mt, mt, mt)` (`c_out = a * c + b * 1` with
// `a > 0, b >= 0`: zero linear hue-angle skew across any exposure and strictly monotonic
// luminance).
fn tone_map_hue_keeping(x: vec3<f32>) -> vec3<f32> {
    let c = max(x, vec3<f32>(0.0));
    let m = max(c.x, max(c.y, c.z));
    let mt = tone_map_aces_scalar(m);
    let c_hue = c * (mt / max(m, 1e-6));
    let ms = max(m - 0.85, 0.0);
    let w = ms / (ms + 4.5);
    return mix(c_hue, vec3<f32>(mt), w);
}

// Pre-exposed linear radiance `x` tone mapped and display-encoded (gamma 2.2).
fn tone_map_display(x: vec3<f32>, identity: bool) -> vec3<f32> {
    var m = clamp(x, vec3<f32>(0.0), vec3<f32>(1.0));
    if (!identity) {
        m = tone_map_hue_keeping(x);
    }
    return pow(m, vec3<f32>(1.0 / 2.2));
}

// Scalar inverse of `tone_map_aces_scalar` on [0, 1).
fn tone_map_aces_inv_scalar(m: f32) -> f32 {
    let a = 2.51 - 2.43 * m;
    let b = 0.03 - 0.59 * m;
    return (-b + sqrt(b * b + 4.0 * a * 0.14 * m)) / (2.0 * a);
}

// Pre-exposed linear radiance that `tone_map_display` maps to display colour `d` in [0, 1).
fn tone_map_undisplay(d: vec3<f32>, identity: bool) -> vec3<f32> {
    let m = pow(clamp(d, vec3<f32>(0.0), vec3<f32>(0.999)), vec3<f32>(2.2));
    if (identity) {
        return m;
    }
    let peak = max(m.x, max(m.y, m.z));
    return m * (tone_map_aces_inv_scalar(peak) / max(peak, 1e-6));
}
