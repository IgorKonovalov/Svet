// Metric Gerstner waves with grazing-foreshortened Nyquist filtering, 2D swell-group crest
// modulation, toroidal shallow-water heightfield gradient sampling, and Snell surface helpers
// (ADR-0029, ADR-0135, ADR-0146). Composed before `hit.wgsl` (group 1 bindings) and `liquid.wgsl`
// (group 2 bindings); the composing pass declares `liquid_params`, `water_wave_tex` and
// `water_bathy_tex`.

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
    foam_scale: f32,
    caustics_scale: f32,
};

const FAR_WATER_DEPTH_M: f32 = 6.0;
const HIT_WW_TEXEL_M: f32 = 0.15;
const HIT_WW_INV_2DX: f32 = 1.0 / 0.30;
const HIT_WW_NORMAL_GAIN: f32 = 1.55;
const HIT_WW_MAX_SLOPE: f32 = 0.46;

// 2D cross-crest swell-group envelope breaking infinite parallel Gerstner plane waves into
// natural finite-length wave packets (ADR-0146): combines two oblique slow-moving group modes
// per wave with exact analytical spatial derivatives `d_env = (dE/dx, dE/dy)` and `env <= 1.0`.
struct LiquidWaveGroup {
    env: f32,
    d_env: vec2<f32>,
};

fn liquid_wave_group(
    dir: vec2<f32>,
    k: f32,
    omega: f32,
    p_m: vec2<f32>,
    time_s: f32,
    idx: u32,
) -> LiquidWaveGroup {
    let perp = vec2<f32>(-dir.y, dir.x);
    let g1 = perp * (0.27 * k) + dir * (0.13 * k);
    let g2 = perp * (-0.19 * k) + dir * (0.21 * k);
    let fi = f32(idx);
    let phi1 = dot(g1, p_m) - (0.065 * omega) * time_s + fi * 2.399963 + 0.7;
    let phi2 = dot(g2, p_m) - (0.105 * omega) * time_s + fi * 4.1317 + 1.9;
    let env = 0.66 + 0.22 * cos(phi1) + 0.12 * cos(phi2);
    let d_env = g1 * (-0.22 * sin(phi1)) + g2 * (-0.12 * sin(phi2));
    return LiquidWaveGroup(env, d_env);
}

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
    var grad = vec2<f32>(0.0);
    for (var k = 0u; k < 4u; k++) {
        let ox = i32(k & 1u);
        let oy = i32(k >> 1u);
        let w = select(1.0 - f.x, f.x, ox == 1) * select(1.0 - f.y, f.y, oy == 1);
        grad += hit_ww_grad_corner(c0 + vec2<i32>(ox, oy), origin, near_b.x) * w;
    }
    grad *= HIT_WW_NORMAL_GAIN * foot_fade * edge_fade;
    // Smooth Stokes slope saturation keeps bold splash crests below ~25 deg so reflected rays
    // stay well-behaved and never produce dark downward-facing cliff bands.
    let g2 = dot(grad, grad);
    let m2 = HIT_WW_MAX_SLOPE * HIT_WW_MAX_SLOPE;
    return grad * (HIT_WW_MAX_SLOPE * inverseSqrt(m2 + g2));
}

// Analytic normal of up to eight grazing-foreshortened, 2D-envelope-modulated metric Gerstner
// waves plus the toroidal 2D shallow-water heightfield `nabla eta` (ADR-0029, ADR-0135,
// ADR-0146) on a `+z` liquid surface at world voxel point `p_s`, ray distance `t_s` voxels,
// view ray `d` and material `m`.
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
    let grazing = max(abs(d.z), 0.06);
    let footprint_m = (max(t_s, 1e-3) * pixel_angle * params.voxel_size) / grazing;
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
        let grp = liquid_wave_group(dir, k, omega, p_m, liquid_params.time_s, i);
        let a_mod = a_eff * grp.env;
        let ka = k * a_mod;
        let theta = k * dot(dir, p_m) - omega * liquid_params.time_s;
        let s = sin(theta);
        let c = cos(theta);
        let qka_s = q * ka * s;
        let qa_c = q * a_eff * c;
        let a_s = a_eff * s;
        tx += vec3<f32>(
            -qka_s * dir.x * dir.x + grp.d_env.x * qa_c * dir.x,
            -qka_s * dir.x * dir.y + grp.d_env.x * qa_c * dir.y,
            ka * dir.x * c + grp.d_env.x * a_s,
        );
        ty += vec3<f32>(
            -qka_s * dir.x * dir.y + grp.d_env.y * qa_c * dir.x,
            -qka_s * dir.y * dir.y + grp.d_env.y * qa_c * dir.y,
            ka * dir.y * c + grp.d_env.y * a_s,
        );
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

// Surface normal of a liquid entry (`entering = true`, ray going into liquid) or exit
// (`entering = false`, ray leaving liquid) face at `p_s`.
fn liquid_face_normal(
    p_s: vec3<f32>,
    t_s: f32,
    d: vec3<f32>,
    axis: i32,
    m: u32,
    px: vec2<u32>,
    entering: bool,
) -> vec3<f32> {
    if (axis == 2 && ((entering && d.z < 0.0) || (!entering && d.z > 0.0))) {
        let n = liquid_wave_normal(p_s, t_s, select(-d, d, entering), m, px);
        return select(-n, n, entering);
    }
    return select(vec3<f32>(0.0), vec3<f32>(-sign(d[axis])), axis_mask(axis));
}

// Refracted ray direction across a liquid face (`entering = true`: air->liquid, `eta = 1/ior`;
// `entering = false`: liquid->air, `eta = ior`), clamped away from grazing inversion on `+z`.
fn liquid_refract_dir(
    d: vec3<f32>,
    n: vec3<f32>,
    eta: f32,
    axis: i32,
    entering: bool,
) -> vec3<f32> {
    let cos_i = clamp(dot(-d, n), 0.0, 1.0);
    let sin2_t = eta * eta * max(1.0 - cos_i * cos_i, 0.0);
    let cos_t = sqrt(max(1.0 - sin2_t, 0.0));
    var rd = normalize(eta * d + (eta * cos_i - cos_t) * n);
    if (entering && axis == 2 && d.z < 0.0 && rd.z > -1e-4) {
        rd = normalize(vec3<f32>(rd.xy, -1e-4));
    } else if (!entering && axis == 2 && d.z > 0.0 && rd.z < 1e-4) {
        rd = normalize(vec3<f32>(rd.xy, 1e-4));
    }
    return rd;
}

// Early submerged start probe for `hit.wgsl`: checks whether camera ray `o + d t` begins inside
// a `LIQUID` voxel and, if it exits the liquid, computes Snell's-window refraction or marks TIR.
struct LiquidSubmergedStart {
    submerged: bool,
    exited: bool,
    tir: bool,
    material: u32,
    exit_t: f32,
    solid_span: f32,
    n: vec3<f32>,
    ro: vec3<f32>,
    rd: vec3<f32>,
};

fn liquid_probe_submerged(o: vec3<f32>, d: vec3<f32>, px: vec2<u32>) -> LiquidSubmergedStart {
    var out = LiquidSubmergedStart(
        false,
        false,
        false,
        0u,
        0.0,
        0.0,
        vec3<f32>(0.0, 0.0, 1.0),
        o,
        d,
    );
    let inv0 = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
    let ent0 = enter_window(o, d, inv0);
    if (!ent0.found || ent0.t != 0.0 || ent0.axis >= 0) {
        return out;
    }
    reset_walk();
    let c0 = tlookup(ent0.v);
    if (c0.size != 0 || !is_liquid(c0.material)) {
        return out;
    }
    out.submerged = true;
    out.material = c0.material;
    let lex = liquid_exit(o, d, BIG);
    if (!lex.found) {
        out.solid_span = lex.t;
        return out;
    }
    let p_ex = o + d * lex.t;
    let liq_n = liquid_face_normal(p_ex, lex.t, d, lex.axis, c0.material, px, false);
    let eta = liquid_ior(c0.material);
    let cos_i = clamp(dot(-d, liq_n), 0.0, 1.0);
    let sin2_t = eta * eta * max(1.0 - cos_i * cos_i, 0.0);
    out.n = liq_n;
    out.exit_t = lex.t;
    out.exited = true;
    if (sin2_t >= 1.0) {
        out.tir = true;
    } else {
        let rd = liquid_refract_dir(d, liq_n, eta, lex.axis, false);
        out.rd = rd;
        out.ro = p_ex + rd * 1e-3;
    }
    return out;
}
