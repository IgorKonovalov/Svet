// The aerial-perspective volume's passes (ADR-0030, Hillaire 2020 section 5.5). `sky_aerial`
// fills the volume (`aerial_at` in sky.wgsl reads it): per froxel column of view 0, a march
// from the camera with one midpoint step a depth slice, each slice's end storing the light
// the atmosphere scattered toward the camera so far, both bodies summed (`bodies_scatter`)
// times `sky.view_scale`, in rgb and the mean over rgb of the transmittance in a.
// `sky_aerial_brute`, the brute-force hook (SKY_AERIAL_BRUTE), writes each internal pixel's
// term at its own hit distance with the same step over 64 slices ending at the hit. The
// medium is the atmosphere's with the height fog's density (`sky.fog`) added to its Mie
// scattering and extinction. Compiled after the prelude, `common.wgsl`,
// `sky_atmosphere.wgsl` and `sky.wgsl`.
//
// Bindings, group 2:
//   0  texture_2d<f32>  aerial_ms_lut   the multiple-scattering LUT
//   1  storage texture  aerial_out      rgba16float: the volume's atlas, or the per-pixel term
//   2  texture_2d<f32>  aerial_hit_pos  the hit pass's rgba32float position + t

@group(2) @binding(0) var aerial_ms_lut: texture_2d<f32>;
@group(2) @binding(1) var aerial_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(2) var aerial_hit_pos: texture_2d<f32>;

// The scaled in-scattered light and the transmittance per channel of a march so far.
struct AerialSum {
    l: vec3<f32>,
    tv: vec3<f32>,
};

// One step of the march from radius `r` along `d`, from `s0` to `s1` km, at its midpoint.
fn aerial_step(acc: ptr<function, AerialSum>, r: f32, d: vec3<f32>, s0: f32, s1: f32) {
    let dt = s1 - s0;
    let p = vec3<f32>(0.0, 0.0, r) + d * (0.5 * (s0 + s1));
    let rs = length(p);
    var m = medium_at(rs - sky.bottom_radius);
    if (sky.fog.x > 0.0) {
        let h = (rs - sky.bottom_radius) * 1000.0 - sky.base_altitude_m;
        let f = vec3<f32>(sky.fog.x * exp(-max(h, 0.0) / max(sky.fog.y, 1.0)));
        m.mie += f;
        m.extinction += f;
    }
    let s = bodies_scatter(sky_transmittance_lut, aerial_ms_lut, p, rs, d, m) * sky.view_scale;
    let ext = max(m.extinction, vec3<f32>(1e-9));
    (*acc).l += (*acc).tv * s * one_minus_exp(m.extinction * dt) / ext;
    (*acc).tv *= exp(-m.extinction * dt);
}

fn aerial_texel(acc: AerialSum) -> vec4<f32> {
    return vec4<f32>(acc.l, (acc.tv.x + acc.tv.y + acc.tv.z) / 3.0);
}

// The camera's radius in km.
fn aerial_r() -> f32 {
    return sky.bottom_radius + max(sky.camera_alt, 0.0);
}

@compute @workgroup_size(8, 8, 1)
fn sky_aerial(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (any(gid.xy >= vec2<u32>(AERIAL_XY))) {
        return;
    }
    let d = aerial_dir((vec2<f32>(gid.xy) + 0.5) / f32(AERIAL_XY));
    let n = max(sky.aerial_slices, 1u);
    var acc = AerialSum(vec3<f32>(0.0), vec3<f32>(1.0));
    var s0 = 0.0;
    for (var k = 1u; k <= n; k++) {
        let x = f32(k) / f32(n);
        let s1 = AERIAL_DEPTH_KM * x * x;
        aerial_step(&acc, aerial_r(), d, s0, s1);
        s0 = s1;
        textureStore(aerial_out, vec2<i32>(gid.xy + vec2<u32>((k - 1u) * AERIAL_XY, 0u)), aerial_texel(acc));
    }
}

@compute @workgroup_size(8, 8, 1)
fn sky_aerial_brute(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (any(gid.xy >= params.size)) {
        return;
    }
    let pos = textureLoad(aerial_hit_pos, vec2<i32>(gid.xy), 0);
    let t_km = select(0.0, pos.w * sky.voxel_size / 1000.0, pos.w < BIG);
    let d = pixel_ray(gid.xy).d;
    var acc = AerialSum(vec3<f32>(0.0), vec3<f32>(1.0));
    var s0 = 0.0;
    for (var k = 1u; k <= 64u; k++) {
        let x = f32(k) / 64.0;
        let s1 = t_km * x * x;
        aerial_step(&acc, aerial_r(), d, s0, s1);
        s0 = s1;
    }
    textureStore(aerial_out, vec2<i32>(gid.xy), aerial_texel(acc));
}
