// The sky-view LUT (ADR-0026, Hillaire 2020 section 5.3): per texel a direction from the
// camera's altitude, by absolute azimuth (x: 0 toward +x east, increasing toward +y north) and
// a horizon-weighted elevation (y: `sky_view_zenith`), and the radiance scattered toward the
// camera along it, the sun's and the moon's summed, times `sky.view_scale`: single scattering,
// and with SKY_MULTISCATTER the multiple-scattering LUT's term. A midpoint march of
// 30 steps to the ground or the top of the atmosphere, each step's in-scattering integrated
// against its extinction. Run every frame a sky is set. Compiled after the prelude and
// `sky_atmosphere.wgsl`.
//
// Bindings, group 0:
//   0  uniform          sky                the sky uniform
//   1  texture_2d<f32>  transmittance_lut  the transmittance LUT
//   2  storage texture  sky_view_out       rgba16float, vec2<u32>(SKY_VIEW_W, SKY_VIEW_H)

@group(0) @binding(0) var<uniform> sky: SkyUniform;
@group(0) @binding(1) var transmittance_lut: texture_2d<f32>;
@group(0) @binding(2) var multiscatter_lut: texture_2d<f32>;
@group(0) @binding(3) var sky_view_out: texture_storage_2d<rgba32float, write>;

const SKY_VIEW_STEPS: u32 = 30u;

// The scaled radiance reaching the camera at radius `r` along `d`.
fn sky_march(r: f32, d: vec3<f32>) -> vec3<f32> {
    let mu = d.z;
    var len = ground_distance(r, mu);
    if (len < 0.0) {
        len = max(sphere_far(r, mu, sky.top_radius), 0.0);
    }
    let dt = len / f32(SKY_VIEW_STEPS);
    let o = vec3<f32>(0.0, 0.0, r);
    var lum = vec3<f32>(0.0);
    var tv = vec3<f32>(1.0);
    for (var i = 0u; i < SKY_VIEW_STEPS; i++) {
        let p = o + d * ((f32(i) + 0.5) * dt);
        let rs = length(p);
        let m = medium_at(rs - sky.bottom_radius);
        let s = bodies_scatter(transmittance_lut, multiscatter_lut, p, rs, d, m) * sky.view_scale;
        let ext = max(m.extinction, vec3<f32>(1e-9));
        lum += tv * s * one_minus_exp(m.extinction * dt) / ext;
        tv *= exp(-m.extinction * dt);
    }
    if (d.z > 0.0 && any(sky.airglow > vec3<f32>(0.0))) {
        lum += sky.airglow * transmittance_from(transmittance_lut, r, d.z) * sky.view_scale;
    }
    return lum;
}

@compute @workgroup_size(8, 8, 1)
fn sky_view(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (any(gid.xy >= vec2<u32>(SKY_VIEW_W, SKY_VIEW_H))) {
        return;
    }
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(vec2<u32>(SKY_VIEW_W, SKY_VIEW_H));
    let r = sky_camera_r();
    let az = uv.x * 2.0 * SKY_PI;
    let zen = sky_view_zenith(uv_to_unit(uv.y, f32(vec2<u32>(SKY_VIEW_W, SKY_VIEW_H).y)), r);
    let d = vec3<f32>(sin(zen) * cos(az), sin(zen) * sin(az), cos(zen));
    textureStore(sky_view_out, vec2<i32>(gid.xy), vec4<f32>(sky_march(r, d), 1.0));
}
