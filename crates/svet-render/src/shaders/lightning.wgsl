// Post-FSR 2 depth-tested 3D forked lightning ribbons (`ADR-0134`, `Plan 0182` Phase 2).
// Compiled after the prelude (`frame/compose.rs`). Draws view-aligned core filament and wide
// ionised-air halo quads for up to 1,500 seeded 3D segments onto `Targets::output` (`Rgba8Unorm`)
// with additive blending, depth-tested against `hit_pos` and `liquid_mul`, strictly after
// `meter_tiles` so `AutoExposure` never pumps.
//
// Bindings, group 0 (VERTEX_FRAGMENT):
//   0  uniform        lightning       `LightningUniform` (`lightning.rs`)
//   1  storage, read  segments        `array<LightningSegment>` (<= 1,500 segments, <= 72 KiB)
//   2  texture_2d     hit_pos         internal-res primary hit positions (`Rgba32Float`, `t` in `.w`)
//   3  texture_2d     liquid_mul      optical liquid surface depth (`Rgba16Float`, `t_s` in `.a`)
//   4  uniform        exposure_state  frame's `ExposureState` (`current` in `.current`)

const LIGHTNING_BIG: f32 = 1.0e20;
const LIGHTNING_Z_NEAR: f32 = 0.20;
const LF_LIQUID_ACTIVE: u32 = 1u;
const LF_IDENTITY_TONE: u32 = 2u;
const LF_AUTO_EXPOSURE: u32 = 4u;

struct LightningUniform {
    cam_origin: vec4<f32>,
    cam_right: vec4<f32>,
    cam_up: vec4<f32>,
    cam_fwd: vec4<f32>,
    cam_misc: vec4<f32>,
    cam_misc2: vec4<f32>,
    stage: vec4<f32>,
    counts: vec4<u32>,
};

struct LightningSegment {
    a_t0: vec4<f32>,
    b_t1: vec4<f32>,
    style: vec4<f32>,
};

struct ExposureState {
    current: f32,
    previous: f32,
    adapted_log2: f32,
    metered_log2: f32,
    frame: u32,
    flags: u32,
    sky: f32,
};

@group(0) @binding(0) var<uniform> lightning: LightningUniform;
@group(0) @binding(1) var<storage, read> segments: array<LightningSegment>;
@group(0) @binding(2) var hit_pos: texture_2d<f32>;
@group(0) @binding(3) var liquid_mul: texture_2d<f32>;
@group(0) @binding(4) var<uniform> exposure_state: ExposureState;

fn l_exposure_now() -> f32 {
    let auto_ex = (lightning.counts.y & LF_AUTO_EXPOSURE) != 0u;
    return max(select(lightning.cam_misc2.y, exposure_state.current, auto_ex), 1e-4);
}

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) world_m: vec3<f32>,
    @location(2) @interpolate(flat) color_rgb: vec3<f32>,
    @location(3) @interpolate(flat) is_halo: f32,
};

fn l_project(p_m: vec3<f32>) -> vec3<f32> {
    let vox_m = lightning.cam_origin.w;
    let rel_m = p_m - lightning.cam_origin.xyz * vox_m;
    let z = dot(rel_m, lightning.cam_fwd.xyz);
    let x = dot(rel_m, lightning.cam_right.xyz);
    let y = dot(rel_m, lightning.cam_up.xyz);
    let z_safe = max(z, 0.05);
    let tl = lightning.cam_right.w;
    let tr = lightning.cam_up.w;
    let tu = lightning.cam_fwd.w;
    let td = lightning.cam_misc.x;
    let u = ((x / z_safe) + tl) / max(tl + tr, 1e-4);
    let v = (tu - (y / z_safe)) / max(tu + td, 1e-4);
    return vec3<f32>(u * 2.0 - 1.0, 1.0 - v * 2.0, z);
}

fn l_collapse() -> VOut {
    return VOut(
        vec4<f32>(2.0, 2.0, 0.0, 1.0),
        vec2<f32>(0.0),
        vec3<f32>(0.0),
        vec3<f32>(0.0),
        0.0,
    );
}

fn l_aces(x: vec3<f32>) -> vec3<f32> {
    return clamp(
        (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
}

@vertex
fn vs_lightning(
    @builtin(vertex_index) vid: u32,
    @builtin(instance_index) iid: u32,
) -> VOut {
    let seg_idx = iid >> 1u;
    let is_halo = (iid & 1u) != 0u;
    if (seg_idx >= lightning.counts.x) {
        return l_collapse();
    }
    let seg = segments[seg_idx];
    let t0 = seg.a_t0.w;
    let t1 = seg.b_t1.w;
    let leader = lightning.cam_misc2.w;
    if (t0 >= leader) {
        return l_collapse();
    }

    var a_m = seg.a_t0.xyz;
    var b_m = seg.b_t1.xyz;
    let seg_frac = clamp((leader - t0) / max(t1 - t0, 1e-4), 0.0, 1.0);
    if (seg_frac < 1.0) {
        b_m = mix(a_m, b_m, seg_frac);
    }

    let vox_m = lightning.cam_origin.w;
    let cam_m = lightning.cam_origin.xyz * vox_m;
    let fwd = lightning.cam_fwd.xyz;
    let z_a0 = dot(a_m - cam_m, fwd);
    let z_b0 = dot(b_m - cam_m, fwd);
    if (z_a0 <= LIGHTNING_Z_NEAR && z_b0 <= LIGHTNING_Z_NEAR) {
        return l_collapse();
    }
    if (z_a0 < LIGHTNING_Z_NEAR) {
        let frac = (LIGHTNING_Z_NEAR - z_a0) / max(z_b0 - z_a0, 1e-5);
        a_m = mix(a_m, b_m, frac);
    } else if (z_b0 < LIGHTNING_Z_NEAR) {
        let frac = (LIGHTNING_Z_NEAR - z_b0) / max(z_a0 - z_b0, 1e-5);
        b_m = mix(b_m, a_m, frac);
    }

    let seg_vec = b_m - a_m;
    let seg_len = length(seg_vec);
    if (seg_len < 1e-4) {
        return l_collapse();
    }
    let mid_m = 0.5 * (a_m + b_m);
    let mid_rel = mid_m - cam_m;
    let z_mid = max(dot(mid_rel, fwd), LIGHTNING_Z_NEAR);
    let tangent = seg_vec / seg_len;
    let view_dir = normalize(mid_rel);
    var side = cross(tangent, view_dir);
    let side_len = length(side);
    if (side_len < 1e-5) {
        side = lightning.cam_right.xyz;
    } else {
        side = side / side_len;
    }

    // Clamp minimum half-width in world metres to >= 1 output pixel so distant forks stay crisp.
    let tan_v = 0.5 * (lightning.cam_fwd.w + lightning.cam_misc.x);
    let px_world = (2.0 * z_mid * tan_v) / max(lightning.cam_misc.z, 1.0);
    let is_fork = seg.style.z > 0.5;
    let min_px = select(1.20, 0.80, is_fork);
    let core_half = max(seg.style.x, px_world * min_px);
    let halo_mul = select(4.8, 3.8, is_fork);
    let half_w = select(core_half, core_half * halo_mul, is_halo);

    // Extend ends slightly to close sharp elbows without bright seams, then clip the spine
    // uniformly against `z_clip` so all 4 ribbon corners stay strictly in front of `0.15 m`.
    let cap_ext = select(core_half * 0.45, half_w * 0.45, is_halo);
    var a_ext = a_m - tangent * cap_ext;
    var b_ext = b_m + tangent * cap_ext;
    let side_z = abs(dot(side, fwd)) * half_w;
    let z_clip = LIGHTNING_Z_NEAR + side_z;
    let za = dot(a_ext - cam_m, fwd);
    let zb = dot(b_ext - cam_m, fwd);
    if (za <= z_clip && zb <= z_clip) {
        return l_collapse();
    }
    if (za < z_clip) {
        let frac = (z_clip - za) / max(zb - za, 1e-5);
        a_ext = mix(a_ext, b_ext, frac);
    } else if (zb < z_clip) {
        let frac = (z_clip - zb) / max(za - zb, 1e-5);
        b_ext = mix(b_ext, a_ext, frac);
    }
    let za_c = dot(a_ext - cam_m, fwd);
    let zb_c = dot(b_ext - cam_m, fwd);
    if (min(za_c, zb_c) - side_z <= 0.15) {
        return l_collapse();
    }

    // 6 vertices -> 2 triangles forming the ribbon quad.
    var u_along = 0.0;
    var v_side = -1.0;
    switch vid {
        case 0u: { u_along = 0.0; v_side = -1.0; }
        case 1u: { u_along = 0.0; v_side = 1.0; }
        case 2u: { u_along = 1.0; v_side = -1.0; }
        case 3u: { u_along = 1.0; v_side = -1.0; }
        case 4u: { u_along = 0.0; v_side = 1.0; }
        default: { u_along = 1.0; v_side = 1.0; }
    }

    let spine_m = mix(a_ext, b_ext, u_along);
    let world_m = spine_m + side * (v_side * half_w);
    let proj = l_project(world_m);

    let age_s = lightning.cam_misc2.z;
    let bolt = lightning.stage.x;
    let ret = lightning.stage.y;
    let sky_scale = max(lightning.stage.z, 1.0);
    let branch_fade = lightning.stage.w;
    let fade = select(1.0, branch_fade, is_fork);
    let energy = seg.style.w;

    // Return-stroke upward travel wave across ~14 ms after ground contact (`age_s >= 0`).
    let rising = select(
        clamp((age_s + 0.002 - (1.0 - t0) * 0.014) * 260.0, 0.0, 1.0),
        0.0,
        age_s < 0.0,
    );
    let leader_gain = select(
        0.08 * (1.0 - rising),
        bolt * select(4.8, 3.0, is_fork),
        age_s < 0.0,
    );
    let stroke_gain = fade * rising * (2.6 * bolt + 14.5 * ret);
    let rad = energy * seg_frac * (leader_gain + stroke_gain) * sky_scale;
    if (rad <= 1e-4) {
        return l_collapse();
    }

    // Normalize additive overlap across short jagged segments so the halo stays a translucent
    // electric blue-violet corona around a razor-sharp white-hot core instead of blooming flat white.
    let scatter_w = seg_len / (seg_len + half_w * 2.2);
    let rgb = select(
        vec3<f32>(0.94, 0.97, 1.0) * rad,
        vec3<f32>(0.24, 0.44, 1.0) * (rad * scatter_w * select(0.18, 0.14, is_fork)),
        is_halo,
    );

    return VOut(
        vec4<f32>(proj.x, proj.y, 0.0, 1.0),
        vec2<f32>(u_along, v_side),
        world_m,
        rgb,
        select(0.0, 1.0, is_halo),
    );
}

@fragment
fn fs_lightning(in: VOut) -> @location(0) vec4<f32> {
    let vox_m = lightning.cam_origin.w;
    let cam_m = lightning.cam_origin.xyz * vox_m;
    let t_frag_m = length(in.world_m - cam_m);

    // Depth test against internal-res primary hit buffer (and water surface when active).
    let out_sz = max(lightning.cam_misc.yz, vec2<f32>(1.0));
    let int_sz = max(vec2<f32>(lightning.cam_misc.w, lightning.cam_misc2.x), vec2<f32>(1.0));
    let i_px = clamp(
        vec2<i32>(floor(in.pos.xy * (int_sz / out_sz))),
        vec2<i32>(0),
        vec2<i32>(int_sz) - vec2<i32>(1),
    );
    let hit_w = textureLoad(hit_pos, i_px, 0).w;
    var scene_t_m = select(LIGHTNING_BIG, hit_w * vox_m, hit_w < LIGHTNING_BIG);
    if ((lightning.counts.y & LF_LIQUID_ACTIVE) != 0u) {
        let liq_t = textureLoad(liquid_mul, i_px, 0).a;
        if (liq_t >= 0.0) {
            scene_t_m = min(scene_t_m, liq_t * vox_m);
        }
    }
    if (scene_t_m < LIGHTNING_BIG && t_frag_m > scene_t_m + 0.35) {
        discard;
    }

    let v = in.uv.y;
    let v2 = v * v;
    if (v2 >= 1.0) {
        discard;
    }
    var prof = 0.0;
    if (in.is_halo > 0.5) {
        let end_fade = smoothstep(0.0, 0.15, in.uv.x) * smoothstep(1.0, 0.85, in.uv.x);
        prof = exp(-4.2 * v2) * clamp(2.0 * (1.0 - v2), 0.0, 1.0) * (0.45 + 0.55 * end_fade);
    } else {
        prof = exp(-6.8 * v2) * clamp(2.8 * (1.0 - v2), 0.0, 1.0);
    }
    let hdr = in.color_rgb * (prof * l_exposure_now());
    if (max(hdr.x, max(hdr.y, hdr.z)) < 1e-4) {
        discard;
    }

    var mapped = clamp(hdr, vec3<f32>(0.0), vec3<f32>(1.0));
    if ((lightning.counts.y & LF_IDENTITY_TONE) == 0u) {
        mapped = l_aces(hdr);
    }
    let enc = pow(mapped, vec3<f32>(1.0 / 2.2));
    return vec4<f32>(enc, 1.0);
}
