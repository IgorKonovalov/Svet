// Night sky analytical rendering (ADR-0032, Plan 0037): flux-conserving cube-binned stars
// integrated via `erf` over each jittered pixel box, air-mass twinkle, and a zero-VRAM
// procedural Milky Way band. Composed after `sky.wgsl` into `composite.wgsl` (`LDR` + FSR 2
// `HDR`) and `liquid.wgsl` (wave-spread water reflections and submerged Snell's window).
//
// Bindings:
//   @group(0) @binding(25) uniform  night       NightUniform (night.rs)
//   @group(2) @binding(17) storage  night_data  array<u32>: 16 sky bodies (words 0..256),
//                                               6*32*32+1 cell offsets (words 256..6401),
//                                               packed GpuStar records (4 words/star from 6401),
//                                               optional mipmapped orthographic MoonMap (ADR-0148)

struct NightUniform {
    cel_col0: vec3<f32>,
    time_s: f32,
    cel_col1: vec3<f32>,
    zero_mag_illuminance: f32,
    cel_col2: vec3<f32>,
    star_gain: f32,
    star_psf_px: f32,
    twinkle: f32,
    milky_way: f32,
    flags: u32,
    star_count: u32,
    body_count: u32,
    moon_earthshine: f32,
    moon_maria: f32,
    tint_hue: vec3<f32>,
    tint_strength: f32,
    tint_log_lo: f32,
    tint_log_hi: f32,
    moon_map_offset: u32,
    moon_map_res: u32,
    moon_disc: vec3<f32>,
    moon_relief: f32,
};

@group(0) @binding(25) var<uniform> night: NightUniform;
@group(2) @binding(17) var<storage, read> night_data: array<u32>;

const NIGHT_STAR_FLUX_UNPACK: f32 = 0.0625; // 1.0 / STAR_FLUX_PACK (16.0)

// J2000 equatorial-to-galactic orthonormal rows (IAU standard).
const MW_GX: vec3<f32> = vec3<f32>(-0.05487556, -0.87343709, -0.48383502);
const MW_GY: vec3<f32> = vec3<f32>(0.49410943, -0.44482963, 0.74698225);
const MW_GZ: vec3<f32> = vec3<f32>(-0.86766615, -0.19807637, 0.45598378);

fn night_on() -> bool {
    return (night.flags & NIGHT_ON) != 0u;
}

// Luminance-preserving Purkinje scotopic night tint (`NightTint`, ADR-0032): called right
// after `meter_of` in `composite.wgsl` (leaving `AutoExposure` bit-identical) and before tone
// mapping / FSR 2 `HDR` output. Shifts dim pixels smoothly in `log10(Y)` toward unit-luminance
// `night.tint_hue` while preserving pixel luminance `Y` identically.
fn apply_night_tint(c: vec3<f32>, ex: f32) -> vec3<f32> {
    if ((night.flags & NIGHT_TINT_ON) == 0u || night.tint_strength <= 0.0) {
        return c;
    }
    let y_pre = luminance(c);
    if (y_pre <= 1e-12) {
        return c;
    }
    let y_scene = y_pre / max(ex, 1e-12);
    let ly = log2(max(y_scene, 1e-12)) * 0.3010299957;
    let t = clamp(
        (ly - night.tint_log_lo) / max(night.tint_log_hi - night.tint_log_lo, 1e-6),
        0.0,
        1.0,
    );
    let s = t * t * (3.0 - 2.0 * t);
    let w = night.tint_strength * (1.0 - s);
    if (w <= 0.0) {
        return c;
    }
    return mix(c, y_pre * night.tint_hue, w);
}

// Attenuates Purkinje `apply_night_tint` across moon-disc coverage on open sky miss pixels
// so cool night tint leaves warm lunar regolith chromaticity untouched (ADR-0148, Plan 0209).
fn apply_night_tint_sky(
    c: vec3<f32>,
    ex: f32,
    d: vec3<f32>,
    px: vec2<u32>,
    is_sky_miss: bool,
) -> vec3<f32> {
    if ((night.flags & NIGHT_TINT_ON) == 0u || night.tint_strength <= 0.0) {
        return c;
    }
    var mask = 1.0;
    let moon_lit = any(sky.moon_e > vec3<f32>(0.0))
        || ((night.flags & NIGHT_MOON_DISC) != 0u && any(night.moon_disc > vec3<f32>(0.0)));
    if (is_sky_miss
        && sky_on()
        && (sky.flags & SKY_UNIFORM) == 0u
        && sky.moon_radius > 0.0
        && moon_lit)
    {
        let v = params.views[view_of(px)];
        let pix = (v.tan_up + v.tan_down) / max(f32(v.rect.w), 1.0);
        mask = max(1.0 - night_disc_cover(d, sky.moon_dir, sky.moon_radius, pix), 0.0);
    }
    if (mask <= 0.0) {
        return c;
    }
    return mix(c, apply_night_tint(c, ex), mask);
}

// Exact disc-averaged Lommel-Seeliger phase integral `Phi_LS(alpha)` at phase angle `alpha`
// in `[0, PI]` (`0.5` at full moon `alpha = 0`, `0` at new moon `alpha = PI`).
fn lommel_seeliger_phase_integral(alpha: f32) -> f32 {
    if (alpha <= 1e-4) {
        return 0.5;
    }
    if (alpha >= SKY_PI - 1e-4) {
        return 0.0;
    }
    let half_a = 0.5 * alpha;
    let s = sin(half_a);
    let t = s / max(cos(half_a), 1e-6);
    let q = 0.25 * alpha;
    let cot_q = cos(q) / max(sin(q), 1e-6);
    return max(0.5 * (1.0 - s * t * log(max(cot_q, 1.0))), 0.0);
}

// Unpacks one `(albedo_unorm, height_unorm)` texel from `night_data` at mip word offset
// `mip_off` and edge resolution `res`.
fn moon_map_texel(mip_off: u32, res: u32, ix: u32, iy: u32) -> vec2<f32> {
    let cx = min(ix, res - 1u);
    let cy = min(iy, res - 1u);
    let idx = cy * res + cx;
    let word = night_data[night.moon_map_offset + mip_off + (idx >> 1u)];
    let packed = (word >> ((idx & 1u) * 16u)) & 0xffffu;
    return vec2<f32>(
        f32(packed & 0xffu) * (1.0 / 255.0),
        f32((packed >> 8u) & 0xffu) * (1.0 / 255.0),
    );
}

// Bilinear `(albedo, height)` lookup at UV `uv` in `[0, 1]^2` for one mip level.
fn moon_map_bilinear(mip_off: u32, res: u32, uv: vec2<f32>) -> vec2<f32> {
    let max_i = i32(res) - 1;
    let p = uv * f32(res) - 0.5;
    let ip = vec2<i32>(floor(p));
    let f = p - floor(p);
    let x0 = u32(clamp(ip.x, 0, max_i));
    let x1 = u32(clamp(ip.x + 1, 0, max_i));
    let y0 = u32(clamp(ip.y, 0, max_i));
    let y1 = u32(clamp(ip.y + 1, 0, max_i));
    let t00 = moon_map_texel(mip_off, res, x0, y0);
    let t10 = moon_map_texel(mip_off, res, x1, y0);
    let t01 = moon_map_texel(mip_off, res, x0, y1);
    let t11 = moon_map_texel(mip_off, res, x1, y1);
    return mix(mix(t00, t10, f.x), mix(t01, t11, f.x), f.y);
}

// Evaluates `(albedo, dh_ddx, dh_ddy)` at one mip level (`need_grad == false` skips the 4
// central-difference height lookups).
fn moon_map_mip_eval(mip: u32, uv: vec2<f32>, need_grad: bool) -> vec3<f32> {
    let base_res = night.moon_map_res;
    let res = base_res >> mip;
    let mip_off = (2u * (base_res * base_res - res * res)) / 3u;
    let center = moon_map_bilinear(mip_off, res, uv);
    if (!need_grad) {
        return vec3<f32>(center.x, 0.0, 0.0);
    }
    let step = 1.0 / f32(res);
    let h_px = moon_map_bilinear(mip_off, res, uv + vec2<f32>(step, 0.0)).y;
    let h_mx = moon_map_bilinear(mip_off, res, uv - vec2<f32>(step, 0.0)).y;
    let h_py = moon_map_bilinear(mip_off, res, uv + vec2<f32>(0.0, step)).y;
    let h_my = moon_map_bilinear(mip_off, res, uv - vec2<f32>(0.0, step)).y;
    // `uv.y` decreases northward (`+dy`), so `dh/d(+dy) = h(uv - step_y) - h(uv + step_y)`.
    return vec3<f32>(center.x, h_px - h_mx, h_my - h_py);
}

// Trilinear `(albedo, dh_ddx, dh_ddy)` sample from the mipmapped `MoonMap` pyramid (`base..16`).
fn moon_map_sample(uv: vec2<f32>, lod: f32, need_grad: bool) -> vec3<f32> {
    let max_mip = countTrailingZeros(night.moon_map_res) - 4u;
    let lod_c = clamp(lod, 0.0, f32(max_mip));
    let m0 = u32(floor(lod_c));
    let m1 = min(m0 + 1u, max_mip);
    let fl = lod_c - f32(m0);
    let s0 = moon_map_mip_eval(m0, uv, need_grad);
    if (m1 == m0 || fl <= 1e-4) {
        return s0;
    }
    let s1 = moon_map_mip_eval(m1, uv, need_grad);
    return mix(s0, s1, fl);
}

// Phased celestial disc shaded in `night.wgsl` (ADR-0148): Lommel-Seeliger phase law,
// celestial-north tangent frame `(u_east, v_north)`, optional mipmapped `MoonMap` albedo and
// LOLA height-gradient terminator crater relief (damped near opposition `alpha -> 0`), and
// optional decoupled eye-adapted `Night::moon_disc` radiance on the primary moon.
fn disc_of_lit(
    d: vec3<f32>,
    l: vec3<f32>,
    e: vec3<f32>,
    radius: f32,
    alt_m: f32,
    pix: f32,
    sun_dir: vec3<f32>,
    lit: bool,
    earthshine: f32,
    maria: f32,
    is_primary_moon: bool,
) -> vec3<f32> {
    if (!lit) {
        return disc_of(d, l, e, radius, alt_m, pix);
    }
    let use_disc_rad = is_primary_moon && (night.flags & NIGHT_MOON_DISC) != 0u;
    if (dot(d, l) <= 0.0 || radius <= 0.0) {
        return vec3<f32>(0.0);
    }
    if (use_disc_rad) {
        if (all(night.moon_disc <= vec3<f32>(0.0))) {
            return vec3<f32>(0.0);
        }
    } else if (all(e <= vec3<f32>(0.0))) {
        return vec3<f32>(0.0);
    }
    let a = asin(min(length(cross(d, l)), 1.0));
    let cover = clamp((radius - a) / max(pix, 1e-6) + 0.5, 0.0, 1.0);
    if (cover <= 0.0) {
        return vec3<f32>(0.0);
    }
    let tr = transmittance(alt_m, l.z);
    var base = vec3<f32>(0.0);
    if (use_disc_rad) {
        base = cover * night.moon_disc * tr;
    } else {
        let h = sin(0.5 * radius);
        let omega = 4.0 * SKY_PI * h * h;
        base = cover * e * tr / max(omega, 1e-12);
    }

    // Project celestial north (`night.cel_col2`) onto the moon plane via exact cross products
    // with `l` so `(u_east, v_north)` stays strictly orthogonal to `l` with natural sky-arc
    // tilt and zero east-west mirroring.
    var north_ref = select(vec3<f32>(0.0, 0.0, 1.0), night.cel_col2, night_on());
    var u_raw = cross(l, north_ref);
    if (dot(u_raw, u_raw) < 1e-6) {
        north_ref = select(vec3<f32>(1.0, 0.0, 0.0), night.cel_col0, night_on());
        u_raw = cross(l, north_ref);
    }
    if (!(dot(u_raw, u_raw) >= 1e-6)) {
        u_raw = cross(l, select(vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(1.0, 0.0, 0.0), abs(l.z) > 0.98));
    }
    let u_east = normalize(u_raw);
    let v_north = cross(u_east, l);

    let perp = d - l * dot(d, l);
    let sin_r = max(sin(radius), 1e-6);
    var dx_d = dot(perp, u_east) / sin_r;
    var dy_d = dot(perp, v_north) / sin_r;
    let r2_raw = dx_d * dx_d + dy_d * dy_d;
    if (r2_raw > 0.9999) {
        let sc = sqrt(0.9999 / r2_raw);
        dx_d *= sc;
        dy_d *= sc;
    }
    let mu_v = sqrt(max(1.0 - (dx_d * dx_d + dy_d * dy_d), 1e-4));
    let n_world = u_east * dx_d + v_north * dy_d - l * mu_v;
    let mu_l = dot(n_world, sun_dir);

    let alpha = atan2(length(cross(l, sun_dir)), -dot(l, sun_dir));

    let has_map = is_primary_moon && night.moon_map_res >= 16u;
    let relief_phase = smoothstep(0.04, 0.32, alpha);
    let relief_w = select(
        0.0,
        night.moon_relief * relief_phase * smoothstep(0.0, 0.12, mu_v),
        has_map && night.moon_relief > 0.0,
    );
    var map_sample = vec3<f32>(0.5, 0.0, 0.0);
    if (has_map && (maria > 0.0 || relief_w > 0.0)) {
        let uv = vec2<f32>(0.5 + 0.5 * dx_d, 0.5 - 0.5 * dy_d);
        let lod = log2(max(0.5 * f32(night.moon_map_res) * pix / sin_r, 1.0));
        map_sample = moon_map_sample(uv, lod, relief_w > 0.0);
    }

    var mu_l_eff = max(mu_l, 0.0);
    if (relief_w > 0.0) {
        let t_u = normalize(u_east - n_world * dot(u_east, n_world));
        let t_v = normalize(v_north - n_world * dot(v_north, n_world));
        var grad = vec2<f32>(map_sample.y, map_sample.z) * (1.85 * relief_w);
        let g_len = length(grad);
        if (g_len > 0.55) {
            grad *= 0.55 / g_len;
        }
        let n_crater = normalize(n_world - (t_u * grad.x + t_v * grad.y));
        let term_gate = smoothstep(-0.04, 0.06, mu_l);
        mu_l_eff = max(dot(n_crater, sun_dir), 0.0) * term_gate;
    }

    var lit_factor = 0.0;
    if (alpha <= 1e-4 && relief_w == 0.0) {
        lit_factor = 1.0;
    } else if (mu_l_eff > 0.0) {
        if (use_disc_rad) {
            lit_factor = 2.0 * (mu_l_eff / max(mu_l_eff + mu_v, 1e-6));
        } else {
            let phi_ls = max(lommel_seeliger_phase_integral(alpha), 1e-4);
            lit_factor = (mu_l_eff / max(mu_l_eff + mu_v, 1e-6)) / phi_ls;
        }
    }
    var shade = max(lit_factor, earthshine);
    if (has_map && maria > 0.0) {
        let alb_factor = map_sample.x * 2.0;
        let limb = 0.88 + 0.12 * pow(mu_v, 0.35);
        shade *= mix(1.0, alb_factor * limb, maria);
    }
    return base * shade;
}

// Primary moon disc shaded with `Night::moon_look`, `MoonMap`, and optional `Night::moon_disc`.
fn night_moon_disc(d: vec3<f32>, alt_m: f32, pix: f32) -> vec3<f32> {
    if (!sky_on() || (sky.flags & SKY_UNIFORM) != 0u) {
        return vec3<f32>(0.0);
    }
    let moon_lit = night_on() && (night.flags & NIGHT_MOON_LIT) != 0u;
    return disc_of_lit(
        d,
        sky.moon_dir,
        sky.moon_e,
        sky.moon_radius,
        alt_m,
        pix,
        sky.sun_dir,
        moon_lit,
        night.moon_earthshine,
        night.moon_maria,
        true,
    );
}

// Sun and moon discs with `Night::moon_look` phase shading when night is active, else flat.
fn night_body_disc(d: vec3<f32>) -> vec3<f32> {
    if (!sky_on() || (sky.flags & SKY_UNIFORM) != 0u) {
        return vec3<f32>(0.0);
    }
    let v = params.views[0];
    let pix = (v.tan_up + v.tan_down) / f32(max(v.rect.w, 1u));
    let alt = sky.camera_alt * 1000.0;
    return disc_of(d, sky.sun_dir, sky.sun_e, sky.sun_radius, alt, pix)
        + night_moon_disc(d, alt, pix);
}

// Antialiased disc coverage in `[0, 1]` for an opaque celestial body of angular `radius` at
// direction `l`, independent of its illuminance (hides stars even behind a dark `e = 0` moon).
fn night_disc_cover(d: vec3<f32>, l: vec3<f32>, radius: f32, pix: f32) -> f32 {
    if (radius <= 0.0 || dot(d, l) <= 0.0) {
        return 0.0;
    }
    let a = asin(min(length(cross(d, l)), 1.0));
    return clamp((radius - a) / max(pix, 1e-6) + 0.5, 0.0, 1.0);
}

fn night_sq(x: f32) -> f32 {
    return x * x;
}

// Whether a star centre at `s_world` is occluded behind the opaque moon sphere.
fn night_occluded_by_moon(s_world: vec3<f32>) -> bool {
    if (!sky_on() || (sky.flags & SKY_UNIFORM) != 0u || sky.moon_radius <= 0.0) {
        return false;
    }
    if (dot(s_world, sky.moon_dir) <= 0.0) {
        return false;
    }
    if (sky.moon_radius >= 1.5707963) {
        return true;
    }
    let cr = cross(s_world, sky.moon_dir);
    let sr = sin(sky.moon_radius);
    return dot(cr, cr) < sr * sr;
}

// Evaluates consumer-supplied `SkyBody` entries (`0..night.body_count`, packed at words
// `NIGHT_BODIES_BASE`..`NIGHT_OFFSETS_BASE`): returns `.xyz` radiance and `.w` max disc
// coverage for star/Milky Way occlusion.
fn night_sky_bodies(d: vec3<f32>, pix: f32, sigma_wave: f32) -> vec4<f32> {
    var rad = vec3<f32>(0.0);
    var occ = 0.0;
    let count = min(night.body_count, MAX_SKY_BODIES);
    if (count == 0u) {
        return vec4<f32>(0.0);
    }
    let alt_m = select(0.0, sky.camera_alt * 1000.0, sky_on());
    let has_atm = sky_on() && (sky.flags & SKY_UNIFORM) == 0u;
    let sun_d = select(vec3<f32>(0.0, 0.0, -1.0), sky.sun_dir, sky_on());
    for (var i = 0u; i < count; i++) {
        let base = NIGHT_BODIES_BASE + i * 16u;
        let b_dir = vec3<f32>(
            bitcast<f32>(night_data[base]),
            bitcast<f32>(night_data[base + 1u]),
            bitcast<f32>(night_data[base + 2u]),
        );
        let radius = bitcast<f32>(night_data[base + 3u]);
        let illum = vec3<f32>(
            bitcast<f32>(night_data[base + 4u]),
            bitcast<f32>(night_data[base + 5u]),
            bitcast<f32>(night_data[base + 6u]),
        );
        let b_flags = night_data[base + 7u];
        let b_dot = dot(d, b_dir);
        if (radius > 0.0 && b_dot > 0.0) {
            let cov = night_disc_cover(d, b_dir, radius, pix);
            occ = max(occ, cov);
            if (any(illum > vec3<f32>(0.0))) {
                if (sigma_wave > 1e-4) {
                    let sig = max(radius, max(pix, sigma_wave));
                    let a = asin(min(length(cross(d, b_dir)), 1.0));
                    let u = a / sig;
                    if (u < 4.5) {
                        let tr = night_transmittance(b_dir);
                        let norm = 1.0 / max(2.0 * PI * sig * sig, 1e-10);
                        rad += illum * tr * (exp(-0.5 * u * u) * norm);
                    }
                } else if (has_atm) {
                    let is_lit = (b_flags & BODY_LIT) != 0u;
                    let es = bitcast<f32>(night_data[base + 14u]);
                    let ma = bitcast<f32>(night_data[base + 15u]);
                    rad += disc_of_lit(d, b_dir, illum, radius, alt_m, pix, sun_d, is_lit, es, ma, false);
                } else if (cov > 0.0) {
                    let h = sin(0.5 * radius);
                    let omega = 4.0 * PI * h * h;
                    rad += cov * illum * night_transmittance(b_dir) / max(omega, 1e-12);
                }
            }
        }
        if ((b_flags & BODY_HAS_TAIL) != 0u && b_dot > 0.0) {
            let t_len = bitcast<f32>(night_data[base + 11u]);
            let t_width = bitcast<f32>(night_data[base + 12u]);
            let t_color = t9e5_unpack(night_data[base + 13u]);
            var t_raw = vec3<f32>(0.0);
            if ((b_flags & BODY_TAIL_AWAY_FROM_SUN) != 0u) {
                t_raw = b_dir * dot(sun_d, b_dir) - sun_d;
            } else {
                let ax = vec3<f32>(
                    bitcast<f32>(night_data[base + 8u]),
                    bitcast<f32>(night_data[base + 9u]),
                    bitcast<f32>(night_data[base + 10u]),
                );
                t_raw = ax - b_dir * dot(ax, b_dir);
            }
            let raw_len = length(t_raw);
            if (raw_len > 1e-5 && t_len > 1e-5) {
                let t_axis = t_raw / raw_len;
                let off = d - b_dir * b_dot;
                let along = dot(off, t_axis);
                if (along >= 0.0 && along <= t_len) {
                    let perp = length(off - t_axis * along);
                    let u = along / t_len;
                    let w_u = max(t_width * (1.0 + 1.8 * u), 1e-5) + 0.35 * sigma_wave;
                    let cross_w = exp(-0.5 * night_sq(perp / w_u));
                    let len_w = pow(max(1.0 - u, 0.0), 1.8);
                    rad += t_color * night_transmittance(d) * (cross_w * len_w);
                }
            }
        }
    }
    return vec4<f32>(rad, occ);
}

fn world_to_cel(d: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(
        dot(night.cel_col0, d),
        dot(night.cel_col1, d),
        dot(night.cel_col2, d),
    );
}

fn cel_to_world(c: vec3<f32>) -> vec3<f32> {
    return night.cel_col0 * c.x + night.cel_col1 * c.y + night.cel_col2 * c.z;
}

// Daylight skip and twilight fade for stars and the Milky Way: strictly `0.0` in daylight
// (`sun_dir.z >= 0.05` with a lit sun) so daytime frames skip the star/Milky Way loop
// byte-identically; smoothly ramps to `1.0` across nautical dusk (`sun_dir.z` 0.05 -> -0.10).
fn night_twilight_weight() -> f32 {
    if (!sky_on() || (sky.flags & SKY_UNIFORM) != 0u || all(sky.sun_e <= vec3<f32>(0.0))) {
        return 1.0;
    }
    if (sky.sun_dir.z >= 0.05) {
        return 0.0;
    }
    return smoothstep(0.05, -0.10, sky.sun_dir.z);
}

// Atmospheric transmittance for a night direction `d`: exact Hillaire transmittance when a
// physical atmosphere is active, or `1.0` above horizon for no-sky/uniform test frames.
fn night_transmittance(d: vec3<f32>) -> vec3<f32> {
    if (!sky_on()) {
        return vec3<f32>(1.0);
    }
    if ((sky.flags & SKY_UNIFORM) != 0u) {
        return select(vec3<f32>(0.0), vec3<f32>(1.0), d.z > 0.0);
    }
    let alt_m = sky.camera_alt * 1000.0;
    return transmittance(alt_m, d.z);
}

// Abramowitz & Stegun 7.1.26 error function approximation (max error 1.5e-7).
fn approx_erf(x: f32) -> f32 {
    let s = select(-1.0, 1.0, x >= 0.0);
    let a = abs(x);
    let t = 1.0 / (1.0 + 0.3275911 * a);
    let p = t * (0.254829592
        + t * (-0.284496736
            + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
    return s * (1.0 - p * exp(-a * a));
}

// Maps a celestial direction `d` to its cube-grid cell index in `0 .. NIGHT_CELLS`, matching
// `night.rs::cube_cell_of` identically.
fn night_cube_cell(d: vec3<f32>) -> u32 {
    let ax = abs(d.x);
    let ay = abs(d.y);
    let az = abs(d.z);
    var face = 0u;
    var u = 0.0;
    var v = 0.0;
    if (ax >= ay && ax >= az) {
        if (d.x >= 0.0) {
            face = 0u;
            u = d.y / ax;
            v = d.z / ax;
        } else {
            face = 1u;
            u = -d.y / ax;
            v = d.z / ax;
        }
    } else if (ay >= az) {
        if (d.y >= 0.0) {
            face = 2u;
            u = -d.x / ay;
            v = d.z / ay;
        } else {
            face = 3u;
            u = d.x / ay;
            v = d.z / ay;
        }
    } else if (d.z >= 0.0) {
        face = 4u;
        u = d.x / az;
        v = d.y / az;
    } else {
        face = 5u;
        u = d.x / az;
        v = -d.y / az;
    }
    let n = f32(NIGHT_CUBE_RES);
    let iu = u32(clamp(floor((u * 0.5 + 0.5) * n), 0.0, n - 1.0));
    let iv = u32(clamp(floor((v * 0.5 + 0.5) * n), 0.0, n - 1.0));
    return face * (NIGHT_CUBE_RES * NIGHT_CUBE_RES) + iv * NIGHT_CUBE_RES + iu;
}

// Cube face basis vectors `(N, U, V)` matching `night_cube_cell`.
struct CubeBasis {
    n: vec3<f32>,
    u: vec3<f32>,
    v: vec3<f32>,
};

fn night_cube_basis(face: u32) -> CubeBasis {
    switch face {
        case 0u: { return CubeBasis(vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(0.0, 0.0, 1.0)); }
        case 1u: { return CubeBasis(vec3<f32>(-1.0, 0.0, 0.0), vec3<f32>(0.0, -1.0, 0.0), vec3<f32>(0.0, 0.0, 1.0)); }
        case 2u: { return CubeBasis(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(-1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0)); }
        case 3u: { return CubeBasis(vec3<f32>(0.0, -1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 0.0, 1.0)); }
        case 4u: { return CubeBasis(vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, 1.0, 0.0)); }
        default: { return CubeBasis(vec3<f32>(0.0, 0.0, -1.0), vec3<f32>(1.0, 0.0, 0.0), vec3<f32>(0.0, -1.0, 0.0)); }
    }
}

// Air-mass-weighted smooth atmospheric twinkle: strictly `1.0` at zenith (`s_world_z >= 0.9999`)
// so zenith stars are bit-identical across `time_s`, rising smoothly toward low elevations.
fn star_twinkle(s_world_z: f32, star_hash: u32) -> f32 {
    if (night.twinkle <= 0.0) {
        return 1.0;
    }
    let z = clamp(s_world_z, 0.05, 1.0);
    let excess = max(1.0 / z - 1.0, 0.0);
    if (excess <= 1e-4) {
        return 1.0;
    }
    let amp = night.twinkle * clamp(excess / (excess + 1.5), 0.0, 1.0) * 0.45;
    let p1 = f32(star_hash & 65535u) * (2.0 * PI / 65536.0);
    let p2 = f32((star_hash >> 16u) & 65535u) * (2.0 * PI / 65536.0);
    let f1 = 2.3 + f32(star_hash & 255u) * (2.5 / 255.0);
    let f2 = 3.7 + f32((star_hash >> 8u) & 255u) * (3.1 / 255.0);
    let wave = 0.6 * sin(night.time_s * f1 + p1) + 0.4 * sin(night.time_s * f2 + p2);
    return max(1.0 + amp * wave, 0.2);
}

// Isotropic 3D hash value noise on the unit sphere (zero periodic gyroid holes or contour
// rings) with an orthonormal octave rotation matrix to eliminate axis alignment.
fn night_hash3(p: vec3<i32>) -> f32 {
    let n = bitcast<u32>(p.x) * 374761393u
        + bitcast<u32>(p.y) * 668265263u
        + bitcast<u32>(p.z) * 2147483647u;
    return f32(hash_u32(n) & 65535u) * (1.0 / 65535.0);
}

fn night_vnoise3(p: vec3<f32>) -> f32 {
    let i = vec3<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let n000 = night_hash3(i + vec3<i32>(0, 0, 0));
    let n100 = night_hash3(i + vec3<i32>(1, 0, 0));
    let n010 = night_hash3(i + vec3<i32>(0, 1, 0));
    let n110 = night_hash3(i + vec3<i32>(1, 1, 0));
    let n001 = night_hash3(i + vec3<i32>(0, 0, 1));
    let n101 = night_hash3(i + vec3<i32>(1, 0, 1));
    let n011 = night_hash3(i + vec3<i32>(0, 1, 1));
    let n111 = night_hash3(i + vec3<i32>(1, 1, 1));
    let nx00 = mix(n000, n100, u.x);
    let nx10 = mix(n010, n110, u.x);
    let nx01 = mix(n001, n101, u.x);
    let nx11 = mix(n011, n111, u.x);
    return mix(mix(nx00, nx10, u.y), mix(nx01, nx11, u.y), u.z);
}

const MW_OCTAVE_ROT: mat3x3<f32> = mat3x3<f32>(
    vec3<f32>(0.00, 0.80, 0.60),
    vec3<f32>(-0.80, 0.36, -0.48),
    vec3<f32>(-0.60, -0.48, 0.64),
);

// Evaluates 4-octave rotated 3D fBm in one loop, returning `.x` = low-frequency 2-octave veil
// and `.y` = full 4-octave detailed cloud density (halves noise taps and LLVM IR size).
fn night_mw_fbm4(p_in: vec3<f32>) -> vec2<f32> {
    var p = p_in;
    var sum_lo = 0.0;
    var sum_all = 0.0;
    var amp = 0.5;
    for (var i = 0u; i < 4u; i++) {
        let v = amp * night_vnoise3(p);
        sum_all += v;
        if (i < 2u) {
            sum_lo += v;
        }
        p = MW_OCTAVE_ROT * (p * 2.08) + vec3<f32>(13.7, 7.3, 19.1);
        amp *= 0.52;
    }
    return vec2<f32>(sum_lo * (1.0 / 0.76), sum_all * (1.0 / 0.9632));
}

// Zero-VRAM procedural galactic Milky Way band in J2000 equatorial coordinates `cel`:
// aligned to the true IAU J2000 galactic basis (`MW_GX` -> Sagittarius Galactic Centre
// `l = 0, b = 0`; `MW_GZ` -> North Galactic Pole `b = +90 deg`), layering a broad cobalt-blue
// outer starlight veil, feathery domain-warped 4-octave 3D fractal star clouds (warm
// golden-cream / rose-amber Sagittarius core -> dusty lavender inner spiral arms -> cobalt/
// periwinkle outer arms), organic fractal Beer-Lambert `exp(-tau)` Great Rift dark dust
// clouds, and fine powdery unresolved stellar granulation stable under FSR 2.
fn milky_way_radiance(cel: vec3<f32>) -> vec3<f32> {
    if (night.milky_way <= 0.0) {
        return vec3<f32>(0.0);
    }
    let g = vec3<f32>(dot(cel, MW_GX), dot(cel, MW_GY), dot(cel, MW_GZ));
    let b = asin(clamp(g.z, -1.0, 1.0));
    let ab = abs(b);
    if (ab > 1.25) {
        return vec3<f32>(0.0);
    }
    let lon = atan2(g.y, g.x);

    // Low-frequency fractal warp so clouds and dust swirl organically along the plane.
    let wx = night_vnoise3(g * 3.4 + vec3<f32>(1.4, 5.2, 2.7)) - 0.5;
    let wy = night_vnoise3(g * 3.4 + vec3<f32>(8.3, 2.1, 6.4)) - 0.5;
    let wz = night_vnoise3(g * 3.4 + vec3<f32>(4.9, 9.6, 1.8)) - 0.5;
    let gw = g + vec3<f32>(wx, wy, wz * 0.65) * 0.24;

    // Wispy multi-scale fractal star clouds: 2-octave billowing veil + 4-octave turbulent detail
    // + concentrated bright star-cloud knots.
    let c_pair = night_mw_fbm4(gw * 4.8 + vec3<f32>(2.1, 4.3, 1.7));
    let cloud_lo = c_pair.x;
    let cloud_hi = c_pair.y;
    let cloud_mix = clamp(cloud_lo * 0.48 + cloud_hi * 0.52, 0.0, 1.0);
    let cloud_knots = pow(clamp(cloud_hi, 0.0, 1.0), 2.6) * 0.85;
    let clouds = mix(0.24, 1.55, pow(cloud_mix, 1.28)) + cloud_knots;

    // Fine powdery unresolved stellar cloud granulation (~18 internal px/cell -> organic
    // starry texture, zero periodic spots or FSR 2 crawl).
    let gr = night_vnoise3(gw * 54.0 + vec3<f32>(17.2, 6.9, 12.3));
    let gran = 0.74 + 0.72 * pow(clamp(gr, 0.0, 1.0), 1.40);

    // Galactic latitude envelopes with organic warped width.
    let b_w = abs(b + wz * 0.060);
    let halo = exp(-night_sq(b_w / 0.46)) * (0.45 + 0.95 * cloud_lo);
    let disk = exp(-night_sq(b_w / 0.20));

    // Longitude brightness profile: blazing Sagittarius Galactic Core (`l = 0`), bright
    // Scutum (`+26 deg`), Cygnus (`+74 deg`) and Carina (`-77 deg`) star clouds, and a
    // distinct, luminous winter outer arm through Cassiopeia / Perseus / Auriga / Orion.
    let bulge = exp(-night_sq(lon / 0.68)) * exp(-night_sq(b_w / 0.28));
    let core = exp(-night_sq((lon - 0.04) / 0.32)) * exp(-night_sq((b + 0.025) / 0.14));
    let scutum = exp(-night_sq((lon - 0.46) / 0.26)) * exp(-night_sq((b + 0.03) / 0.14));
    let cygnus = exp(-night_sq((lon - 1.30) / 0.36)) * exp(-night_sq((b - 0.02) / 0.16));
    let carina = exp(-night_sq((lon + 1.35) / 0.36)) * exp(-night_sq((b + 0.02) / 0.16));
    let inner_arm = exp(-night_sq(lon / 1.45));
    let arm_gain = 0.62 + 0.48 * inner_arm + 0.65 * scutum + 0.56 * cygnus + 0.48 * carina;

    // Organic ragged dark dust clouds & Great Rift (`l in [-50 deg, +90 deg]`): 4-octave
    // billowing fractal opacity with mild plane elongation (`1.25x`) and feathery patchy
    // edges, attenuated by wavelength-dependent Beer-Lambert extinction.
    let g_dust = vec3<f32>(gw.x, gw.y, gw.z * 1.25);
    let d_pair = night_mw_fbm4(g_dust * 6.0 + vec3<f32>(11.3, 4.7, 8.1));
    let dust_f = d_pair.x * 0.55 + d_pair.y * 0.45;
    let b_rift = b - 0.022 * sin(lon * 2.1 + 0.4) + wz * 0.050;
    let rift_spine = exp(-night_sq(b_rift / 0.105));
    let rift_skirt = exp(-night_sq(b_rift / 0.22));
    let great_rift_lon = smoothstep(-1.10, -0.30, lon) * (1.0 - smoothstep(1.30, 1.95, lon));
    let rift_env = 0.42 + 0.68 * great_rift_lon;
    let dust_patch = smoothstep(0.43, 0.74, dust_f) * rift_spine
        + 0.45 * smoothstep(0.48, 0.78, d_pair.y) * rift_skirt;
    let tau_dust = dust_patch * rift_env * 2.85;
    let extinction = exp(-tau_dust * vec3<f32>(0.76, 0.98, 1.34));

    // Astrophotographic multi-hue palette: deep sapphire-cobalt outer veil -> luminous
    // periwinkle/lavender spiral arms -> warm golden-cream / amber-rose Sagittarius core
    // (rich enough to preserve warm-to-cool chroma separation under Purkinje `NightTint`).
    let halo_col = vec3<f32>(0.30, 0.58, 1.54);
    let outer_col = mix(
        vec3<f32>(0.58, 0.82, 1.50),
        vec3<f32>(1.18, 0.90, 1.32),
        smoothstep(0.32, 0.74, cloud_hi),
    );
    let inner_col = mix(
        vec3<f32>(0.96, 0.86, 1.38),
        vec3<f32>(1.44, 0.98, 1.24),
        smoothstep(0.28, 0.72, cloud_hi),
    );
    let core_col = vec3<f32>(1.82, 1.32, 0.84);
    let heart_col = vec3<f32>(2.04, 1.58, 1.08);

    let disk_col = mix(
        mix(outer_col, inner_col, clamp(inner_arm * 0.85 + 0.38 * cygnus, 0.0, 1.0)),
        core_col,
        clamp(bulge * 1.15 + 0.50 * scutum, 0.0, 1.0),
    );
    let core_emit = heart_col * (core * (0.80 + 0.90 * cloud_hi) * 1.65);
    let disk_emit = disk_col * (disk * arm_gain * (1.0 + 1.15 * bulge) * clouds);
    let halo_emit = halo_col * (halo * (0.34 + 0.24 * inner_arm));

    let rad = (halo_emit + (disk_emit + core_emit) * gran) * extinction;
    return rad * (night.milky_way * 0.0074);
}

// Evaluates the deduplicated 3x3 cube neighborhood of `cel` and integrates every catalogue star
// over pixel `px`'s jittered box via `erf`, conserving total flux across every FSR 2 jitter phase.
fn night_stars_at(px: vec2<u32>, cel: vec3<f32>, twilight: f32) -> vec3<f32> {
    if (night.star_count == 0u || night.zero_mag_illuminance <= 0.0 || night.star_gain <= 0.0) {
        return vec3<f32>(0.0);
    }
    let vi = view_of(px);
    let v = params.views[vi];
    let hv = (v.tan_up + v.tan_down) * 0.5;
    let cv = (v.tan_up - v.tan_down) * 0.5;
    let rect_f = vec2<f32>(v.rect.zw);
    let px_rel = vec2<f32>(px - v.rect.xy) + 0.5 + v.jitter;
    let da_x = (v.unit_scale * hv * v.aspect) / max(rect_f.x, 1.0);
    let da_y = (2.0 * hv) / max(rect_f.y, 1.0);
    let da_plane = da_x * da_y;
    let sigma = max(night.star_psf_px, 0.25);
    let inv_s = 1.0 / (1.41421356 * sigma);
    let cutoff = 4.5 * sigma + 0.5;
    let base_scale = night.zero_mag_illuminance * night.star_gain * twilight * NIGHT_STAR_FLUX_UNPACK;

    let c0 = night_cube_cell(cel);
    let face0 = c0 / (NIGHT_CUBE_RES * NIGHT_CUBE_RES);
    let rem = c0 - face0 * (NIGHT_CUBE_RES * NIGHT_CUBE_RES);
    let iu0 = i32(rem % NIGHT_CUBE_RES);
    let iv0 = i32(rem / NIGHT_CUBE_RES);
    let basis = night_cube_basis(face0);
    let n_res = i32(NIGHT_CUBE_RES);
    let inv_n = 1.0 / f32(NIGHT_CUBE_RES);

    // Collect unique 3x3 neighbor cells first so the star loop runs once per dynamic `n_cells`,
    // preventing LLVM/driver unrolling of the inner star-integration body 9x.
    var cells: array<u32, 9>;
    var n_cells = 0u;
    for (var dv = -1; dv <= 1; dv++) {
        for (var du = -1; du <= 1; du++) {
            let nu = iu0 + du;
            let nv = iv0 + dv;
            var cell = 0u;
            let out_u = nu < 0 || nu >= n_res;
            let out_v = nv < 0 || nv >= n_res;
            if (!out_u && !out_v) {
                cell = face0 * (NIGHT_CUBE_RES * NIGHT_CUBE_RES) + u32(nv) * NIGHT_CUBE_RES + u32(nu);
            } else {
                if (out_u && out_v) {
                    continue;
                }
                let tu = (f32(nu) + 0.5) * inv_n * 2.0 - 1.0;
                let tv = (f32(nv) + 0.5) * inv_n * 2.0 - 1.0;
                cell = night_cube_cell(basis.n + basis.u * tu + basis.v * tv);
                var dup = false;
                for (var k = 0u; k < n_cells; k++) {
                    if (cells[k] == cell) {
                        dup = true;
                        break;
                    }
                }
                if (dup) {
                    continue;
                }
            }
            cells[n_cells] = cell;
            n_cells += 1u;
        }
    }

    var sum = vec3<f32>(0.0);
    for (var ci = 0u; ci < n_cells; ci++) {
        let cell = cells[ci];
        let start = night_data[NIGHT_OFFSETS_BASE + cell];
        let end = night_data[NIGHT_OFFSETS_BASE + cell + 1u];
        for (var si = start; si < end; si++) {
            let wbase = NIGHT_STARS_BASE + si * 4u;
            let w0 = night_data[wbase];
            let w1 = night_data[wbase + 1u];
            let w2 = night_data[wbase + 2u];
            let s_cel = vec3<f32>(bitcast<f32>(w0), bitcast<f32>(w1), bitcast<f32>(w2));
            let s_world = cel_to_world(s_cel);
            let z_proj = dot(s_world, v.fwd);
            if (z_proj <= 1e-4) {
                continue;
            }
            let tx = dot(s_world, v.right) / z_proj;
            let ty = dot(s_world, v.up) / z_proj;
            let nx = tx / (hv * v.aspect);
            let ny = (cv - ty) / hv;
            let star_u = vec2<f32>((nx + v.unit_offset) / v.unit_scale, ny * 0.5 + 0.5);
            let delta = px_rel - star_u * rect_f;
            if (abs(delta.x) > cutoff || abs(delta.y) > cutoff) {
                continue;
            }
            if (night_occluded_by_moon(s_world)) {
                continue;
            }
            let tr = night_transmittance(s_world);
            if (all(tr <= vec3<f32>(0.0))) {
                continue;
            }
            let wx = max(0.5 * (approx_erf((delta.x + 0.5) * inv_s) - approx_erf((delta.x - 0.5) * inv_s)), 0.0);
            let wy = max(0.5 * (approx_erf((delta.y + 0.5) * inv_s) - approx_erf((delta.y - 0.5) * inv_s)), 0.0);
            let weight = wx * wy;
            if (weight <= 0.0) {
                continue;
            }
            let omega_px = da_plane * (z_proj * z_proj * z_proj);
            let flux_rgb = t9e5_unpack(night_data[wbase + 3u]) * base_scale;
            let sh = hash_u32(w0 ^ hash_u32(w1 ^ w2));
            let tw = star_twinkle(s_world.z, sh);
            sum += flux_rgb * tr * (tw * weight / max(omega_px, 1e-12));
        }
    }
    return sum;
}

// Direct miss-pixel night sky radiance (`composite.wgsl`): Milky Way + flux-conserving `erf`
// stars (occluded behind moon and opaque sky bodies) + consumer sky bodies, skipped by a single
// uniform branch in daylight when no bodies are active.
fn night_sky_at(px: vec2<u32>, d: vec3<f32>) -> vec3<f32> {
    if (!night_on()) {
        return vec3<f32>(0.0);
    }
    let twilight = night_twilight_weight();
    if (twilight <= 0.0 && night.body_count == 0u) {
        return vec3<f32>(0.0);
    }
    let v = params.views[view_of(px)];
    let pix = (v.tan_up + v.tan_down) / max(f32(v.rect.w), 1.0);
    let bodies = night_sky_bodies(d, pix, 0.0);
    var out = bodies.xyz;
    if (twilight <= 0.0) {
        return out;
    }
    var occ = bodies.w;
    if (sky_on() && (sky.flags & SKY_UNIFORM) == 0u && sky.moon_radius > 0.0) {
        occ = max(occ, night_disc_cover(d, sky.moon_dir, sky.moon_radius, pix));
    }
    let vis = max(1.0 - occ, 0.0);
    if (vis <= 0.0) {
        return out;
    }
    let cel = world_to_cel(d);
    var star_bg = vec3<f32>(0.0);
    if (night.milky_way > 0.0) {
        let horiz = select(smoothstep(0.0, 0.08, d.z), 1.0, !sky_on());
        if (horiz > 0.0) {
            let tr = night_transmittance(d);
            star_bg += milky_way_radiance(cel) * tr * (twilight * horiz);
        }
    }
    star_bg += night_stars_at(px, cel, twilight);
    return out + star_bg * vis;
}

// Reflected or refracted night sky radiance for `liquid.wgsl` along direction `r_dir`: Milky Way
// plus angular Gaussian stars widened by wave roughness `sigma_wave` and consumer sky bodies.
fn night_sky_reflected(r_dir: vec3<f32>, px: vec2<u32>, sigma_wave: f32) -> vec3<f32> {
    if (!night_on()) {
        return vec3<f32>(0.0);
    }
    let twilight = night_twilight_weight();
    if (twilight <= 0.0 && night.body_count == 0u) {
        return vec3<f32>(0.0);
    }
    let v = params.views[view_of(px)];
    let pix = (v.tan_up + v.tan_down) / max(f32(v.rect.w), 1.0);
    let bodies = night_sky_bodies(r_dir, pix, sigma_wave);
    var out = bodies.xyz;
    if (twilight <= 0.0) {
        return out;
    }
    var occ = bodies.w;
    if (sky_on() && (sky.flags & SKY_UNIFORM) == 0u && sky.moon_radius > 0.0 && sigma_wave <= 1e-4) {
        occ = max(occ, night_disc_cover(r_dir, sky.moon_dir, sky.moon_radius, pix));
    }
    let vis = max(1.0 - occ, 0.0);
    if (vis <= 0.0) {
        return out;
    }
    let cel = world_to_cel(r_dir);
    var star_bg = vec3<f32>(0.0);
    if (night.milky_way > 0.0) {
        let horiz = select(smoothstep(0.0, 0.08, r_dir.z), 1.0, !sky_on());
        if (horiz > 0.0) {
            let tr = night_transmittance(r_dir);
            star_bg += milky_way_radiance(cel) * tr * (twilight * horiz);
        }
    }
    if (night.star_count == 0u || night.zero_mag_illuminance <= 0.0 || night.star_gain <= 0.0) {
        return out + star_bg * vis;
    }
    let sigma_px = max(night.star_psf_px, 0.25) * pix;
    let sigma_w = 0.50 * sigma_wave;
    let sigma = sqrt(sigma_px * sigma_px + sigma_w * sigma_w);
    let cutoff = 4.0 * sigma;
    let sin_cutoff = sin(min(cutoff, 1.5707963));
    let sin_cutoff2 = sin_cutoff * sin_cutoff;
    let norm = 1.0 / max(2.0 * PI * sigma * sigma, 1e-10);
    let base_scale = night.zero_mag_illuminance * night.star_gain * twilight * NIGHT_STAR_FLUX_UNPACK;

    let c0 = night_cube_cell(cel);
    let face0 = c0 / (NIGHT_CUBE_RES * NIGHT_CUBE_RES);
    let rem = c0 - face0 * (NIGHT_CUBE_RES * NIGHT_CUBE_RES);
    let iu0 = i32(rem % NIGHT_CUBE_RES);
    let iv0 = i32(rem / NIGHT_CUBE_RES);
    let basis = night_cube_basis(face0);
    let n_res = i32(NIGHT_CUBE_RES);
    let inv_n = 1.0 / f32(NIGHT_CUBE_RES);

    var cells: array<u32, 9>;
    var n_cells = 0u;
    for (var dv = -1; dv <= 1; dv++) {
        for (var du = -1; du <= 1; du++) {
            let nu = iu0 + du;
            let nv = iv0 + dv;
            var cell = 0u;
            let out_u = nu < 0 || nu >= n_res;
            let out_v = nv < 0 || nv >= n_res;
            if (!out_u && !out_v) {
                cell = face0 * (NIGHT_CUBE_RES * NIGHT_CUBE_RES) + u32(nv) * NIGHT_CUBE_RES + u32(nu);
            } else {
                if (out_u && out_v) {
                    continue;
                }
                let tu = (f32(nu) + 0.5) * inv_n * 2.0 - 1.0;
                let tv = (f32(nv) + 0.5) * inv_n * 2.0 - 1.0;
                cell = night_cube_cell(basis.n + basis.u * tu + basis.v * tv);
                var dup = false;
                for (var k = 0u; k < n_cells; k++) {
                    if (cells[k] == cell) {
                        dup = true;
                        break;
                    }
                }
                if (dup) {
                    continue;
                }
            }
            cells[n_cells] = cell;
            n_cells += 1u;
        }
    }

    for (var ci = 0u; ci < n_cells; ci++) {
        let cell = cells[ci];
        let start = night_data[NIGHT_OFFSETS_BASE + cell];
        let end = night_data[NIGHT_OFFSETS_BASE + cell + 1u];
        for (var si = start; si < end; si++) {
            let wbase = NIGHT_STARS_BASE + si * 4u;
            let w0 = night_data[wbase];
            let w1 = night_data[wbase + 1u];
            let w2 = night_data[wbase + 2u];
            let s_cel = vec3<f32>(bitcast<f32>(w0), bitcast<f32>(w1), bitcast<f32>(w2));
            if (dot(cel, s_cel) <= 0.0) {
                continue;
            }
            let cr = cross(cel, s_cel);
            let cr2 = dot(cr, cr);
            if (cutoff < 1.5707963 && cr2 > sin_cutoff2) {
                continue;
            }
            let a = asin(min(sqrt(cr2), 1.0));
            if (a > cutoff) {
                continue;
            }
            let s_world = cel_to_world(s_cel);
            if (night_occluded_by_moon(s_world)) {
                continue;
            }
            let tr = night_transmittance(s_world);
            if (all(tr <= vec3<f32>(0.0))) {
                continue;
            }
            let u = a / sigma;
            let flux_rgb = t9e5_unpack(night_data[wbase + 3u]) * base_scale;
            let sh = hash_u32(w0 ^ hash_u32(w1 ^ w2));
            let tw = star_twinkle(s_world.z, sh);
            star_bg += flux_rgb * tr * (tw * exp(-0.5 * u * u) * norm);
        }
    }
    return out + star_bg * vis;
}
