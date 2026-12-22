// The sky as the frame's passes read it (ADR-0026): the sky uniform and the LUTs in group 0,
// and the lookups later plans rely on. Compiled after `common.wgsl` and
// `sky_atmosphere.wgsl`. With no sky set the uniform is all zero and `sky_on()` false.
//
// Bindings, group 0 (beside common.wgsl's):
//  16  uniform  sky                    the sky uniform (sky.rs `SkyUniform`)
//  17  texture  sky_transmittance_lut  the transmittance LUT, by radius and zenith cosine
//  18  texture  sky_view_lut           the sky-view LUT, radiance times `sky.view_scale`

@group(0) @binding(16) var<uniform> sky: SkyUniform;
@group(0) @binding(17) var sky_transmittance_lut: texture_2d<f32>;
@group(0) @binding(18) var sky_view_lut: texture_2d<f32>;

fn sky_on() -> bool {
    return (sky.flags & SKY_ON) != 0u;
}

// The sky's mean irradiance over the part above the horizon of the hemisphere about direction
// `dir`'s axis, from `e` (`E_sky` per direction, the sky irradiance pass's buffer as a pass
// binds it): `E_sky` over that part's cosine-weighted share, 1 for +z, a half sideways and 0
// for -z (`E_sky` is 0 there). A visibility counts a ray below the horizon blocked, so a face's
// sky term is its visibility times this, which is the sky ray's expectation.
fn sky_open_irradiance_in(e: array<vec4<f32>, 6>, dir: u32) -> vec3<f32> {
    if (dir == 4u) {
        return vec3<f32>(0.0);
    }
    var a = e;
    return a[dir].xyz * select(2.0, 1.0, dir == 5u);
}

// Ground-reflected skylight share of mean horizontal `E_sky` on downward-facing (`-Z`) entity
// faces: matches adjacent shaded world overhangs (whose `gradient27_normal` tilts horizontally
// under `LIGHTING_SKY_SMOOTHED`) while staying 0 in caves where `pair_x == 0` or `!sky_on()`.
const ENTITY_GROUND_BOUNCE: f32 = 0.35;

// The sky's irradiance above the horizon about shading normal `n` (`sky_open_irradiance_in` of
// the directions `n` leans toward, mixed by `n_a^2`): a face's own direction's for an axis
// normal.
fn sky_open_by_normal_in(e: array<vec4<f32>, 6>, n: vec3<f32>) -> vec3<f32> {
    var s = vec3<f32>(0.0);
    var weight = 0.0;
    for (var a = 0u; a < 3u; a++) {
        let w = n[a] * n[a];
        s += sky_open_irradiance_in(e, 2u * a + select(0u, 1u, n[a] > 0.0)) * w;
        weight += w;
    }
    return s / max(weight, 1e-6);
}

// `sky_open_by_normal_in` for an entity hit (`entity` true) or world hit (`entity` false).
// World hits and upward/vertical entity faces (`n.z >= 0.0`) return `sky_open_by_normal_in`
// unchanged. On downward-facing entity faces (`n.z < 0.0`), `sky_ray_frame` reflects `n.z`
// across the horizon so `sky_ray` yields open-sky expectation `0.5 * (1 - n.z)`; dividing the
// horizontal lobe by `(1 - n.z)` preserves continuity at `n.z == 0` while the `-Z` lobe takes
// `ENTITY_GROUND_BOUNCE` times the mean horizontal `E_sky`.
fn sky_open_by_normal_for(e: array<vec4<f32>, 6>, n: vec3<f32>, entity: bool) -> vec3<f32> {
    if (!entity || n.z >= 0.0) {
        return sky_open_by_normal_in(e, n);
    }
    let wx = n.x * n.x;
    let wy = n.y * n.y;
    let wz = n.z * n.z;
    let horiz = sky_open_irradiance_in(e, select(0u, 1u, n.x > 0.0)) * wx
        + sky_open_irradiance_in(e, select(2u, 3u, n.y > 0.0)) * wy;
    let ground = ENTITY_GROUND_BOUNCE * 0.25 * (e[0].xyz + e[1].xyz + e[2].xyz + e[3].xyz);
    return (horiz / (1.0 - n.z) + ground * wz) / max(wx + wy + wz, 1e-6);
}

// The pair's sky term at a lighting pixel (ADR-0070): the visibility pair's long mean `pair_x`
// times the sky's open irradiance about `n`, pre-exposed, where this frame's visibility sample
// `vis_a` says the sky ray was cast; 0 elsewhere and with no sky. The direct part does not
// carry it: the filter's input and the composite's unfiltered sum add it each frame, so the
// pair is the term's only history.
fn sky_pair_term_for(
    e: array<vec4<f32>, 6>,
    pair_x: f32,
    vis_a: f32,
    n: vec3<f32>,
    entity: bool,
) -> vec3<f32> {
    if (vis_a <= 0.5 || !sky_on()) {
        return vec3<f32>(0.0);
    }
    return pair_x * sky_open_by_normal_for(e, n, entity) * exposure_now();
}

fn sky_pair_term(e: array<vec4<f32>, 6>, pair_x: f32, vis_a: f32, n: vec3<f32>) -> vec3<f32> {
    return sky_pair_term_for(e, pair_x, vis_a, n, false);
}

// World position `p` in voxels to metres above the planet's surface.
fn sky_altitude(p: vec3<f32>) -> f32 {
    return (p.z - sky.altitude_zero_z) * sky.voxel_size + sky.base_altitude_m;
}

// The transmittance from altitude `alt_m` metres along zenith cosine `mu` to space.
fn transmittance(alt_m: f32, mu: f32) -> vec3<f32> {
    let r = sky.bottom_radius + max(alt_m, 0.0) / 1000.0;
    return transmittance_from(sky_transmittance_lut, r, mu);
}

// Linear radiance in frame units, not pre-exposed, from unit world direction `d`: the sky-view
// LUT's in-scattering (the bodies' discs not included); the uniform test sky's radiance above
// the horizon and 0 below; 0 with no sky.
fn sky_radiance(d: vec3<f32>) -> vec3<f32> {
    if (!sky_on()) {
        return vec3<f32>(0.0);
    }
    return sky_view_radiance(sky_view_lut, d);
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

// Compact 3D gyroid pattern on moon-local sphere normal `n_local` for procedural lunar maria
// (`+0 B` texture VRAM, ADR-0032).
fn lunar_maria(n_local: vec3<f32>) -> f32 {
    let p1 = n_local * 2.6 + vec3<f32>(0.4, -0.7, 1.1);
    let p2 = n_local * 5.4 + vec3<f32>(2.1, 1.3, -0.5);
    let p3 = n_local * 11.5 + vec3<f32>(-1.4, 2.8, 0.6);
    let g1 = dot(sin(p1), cos(p1.yzx));
    let g2 = dot(sin(p2), cos(p2.yzx));
    let g3 = dot(sin(p3), cos(p3.yzx));
    let basin = g1 + 0.5 * g2;
    return smoothstep(-0.35, 0.55, basin) * 0.75 + (0.5 + 0.22 * g3) * 0.25;
}

// The sun's and the moon's discs as radiance from unit world direction `d`: inside a body's
// angular radius `E T / Omega`, T the transmittance from the camera's altitude toward it and
// Omega its disc's solid angle, with an edge one pixel of view 0 wide; 0 with no sky or the
// uniform test sky. When `moon_lit` is true, the moon uses Lommel-Seeliger phase shading
// (`BodyLook::Lit`, ADR-0032).
fn body_disc_lit(d: vec3<f32>, moon_lit: bool, moon_earthshine: f32, moon_maria: f32) -> vec3<f32> {
    if (!sky_on() || (sky.flags & SKY_UNIFORM) != 0u) {
        return vec3<f32>(0.0);
    }
    let v = params.views[0];
    let pix = (v.tan_up + v.tan_down) / f32(max(v.rect.w, 1u));
    let alt = sky.camera_alt * 1000.0;
    return disc_of(d, sky.sun_dir, sky.sun_e, sky.sun_radius, alt, pix)
        + disc_of_lit(
            d,
            sky.moon_dir,
            sky.moon_e,
            sky.moon_radius,
            alt,
            pix,
            sky.sun_dir,
            moon_lit,
            moon_earthshine,
            moon_maria,
        );
}

fn body_disc(d: vec3<f32>) -> vec3<f32> {
    return body_disc_lit(d, false, 0.0, 0.0);
}

// One body's disc ([`body_disc_lit`]): the angle to its centre from `|d x l|`, which keeps its
// digits at the disc's size where `acos` of the dot does not. With `lit == true`, shades the
// sphere by Lommel-Seeliger lit by `sun_dir` (exact flux normalization clamped at `1e-4` for
// new moon), optional `earthshine` on the dark limb, and optional procedural lunar `maria`.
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
) -> vec3<f32> {
    if (all(e <= vec3<f32>(0.0)) || dot(d, l) <= 0.0 || radius <= 0.0) {
        return vec3<f32>(0.0);
    }
    let a = asin(min(length(cross(d, l)), 1.0));
    let cover = clamp((radius - a) / max(pix, 1e-6) + 0.5, 0.0, 1.0);
    if (cover <= 0.0) {
        return vec3<f32>(0.0);
    }
    let h = sin(0.5 * radius);
    let omega = 4.0 * SKY_PI * h * h;
    let base = cover * e * transmittance(alt_m, l.z) / max(omega, 1e-12);
    if (!lit) {
        return base;
    }
    let cos_alpha = clamp(-dot(l, sun_dir), -1.0, 1.0);
    let alpha = acos(cos_alpha);
    let phi_ls = max(lommel_seeliger_phase_integral(alpha), 1e-4);
    let ref_v = select(vec3<f32>(0.0, 0.0, 1.0), vec3<f32>(1.0, 0.0, 0.0), abs(l.z) > 0.98);
    let u_m = normalize(cross(ref_v, l));
    let v_m = cross(l, u_m);
    let perp = d - l * dot(d, l);
    let inv_sin_r = 1.0 / max(sin(radius), 1e-6);
    var dx_d = dot(perp, u_m) * inv_sin_r;
    var dy_d = dot(perp, v_m) * inv_sin_r;
    let r2_raw = dx_d * dx_d + dy_d * dy_d;
    if (r2_raw > 0.9999) {
        let sc = sqrt(0.9999 / r2_raw);
        dx_d *= sc;
        dy_d *= sc;
    }
    let mu_v = sqrt(max(1.0 - (dx_d * dx_d + dy_d * dy_d), 1e-4));
    let n_world = u_m * dx_d + v_m * dy_d - l * mu_v;
    let mu_l = dot(n_world, sun_dir);
    var lit_factor = 0.0;
    if (mu_l > 0.0) {
        lit_factor = (mu_l / max(mu_l + mu_v, 1e-6)) / phi_ls;
    }
    var shade = max(lit_factor, earthshine);
    if (maria > 0.0) {
        let m_val = lunar_maria(vec3<f32>(dx_d, dy_d, mu_v));
        shade *= mix(1.0, 0.58 + 0.62 * m_val, maria);
    }
    return base * shade;
}

fn disc_of(d: vec3<f32>, l: vec3<f32>, e: vec3<f32>, radius: f32, alt_m: f32, pix: f32) -> vec3<f32> {
    return disc_of_lit(d, l, e, radius, alt_m, pix, sky.sun_dir, false, 0.0, 0.0);
}

// The key light's unshadowed irradiance at a hit at `p` with normal `n` (ADR-0027): `E T(alt,
// l.z) max(n.l, 0)`, E its illuminance, T the transmittance from the hit's altitude toward its
// centre `l`; 0 with no key light.
fn key_light_at(p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    if ((sky.flags & SKY_KEY) == 0u) {
        return vec3<f32>(0.0);
    }
    let l = sky.key_dir;
    return sky.key_e * transmittance(sky_altitude(p), l.z) * max(dot(n, l), 0.0);
}

// A miss's distance under the mist: past any hit, so a level or downward ray under its base
// never leaves it.
const MIST_FAR_M: f32 = 1e5;

// The mist's optical depth from altitude `h_m` metres along zenith cosine `dz` over `t_m`
// metres: the density `sky.mist.x` under its base `sky.mist.z`, falling by `e` each falloff
// `sky.mist.y` over it. The path splits at the base plane: the share `below` under it at the
// full density, the rest from heights `u0` to `u1` over the base in closed form,
// `L exp(-u0 / F) (1 - exp(-x)) / x` with `x = (u1 - u0) / F`.
fn mist_depth(h_m: f32, dz: f32, t_m: f32) -> f32 {
    let f = sky.mist.y;
    let a = h_m - sky.mist.z;
    let lo = min(a, a + dz * t_m);
    let hi = max(a, a + dz * t_m);
    let below = select(select(0.0, 1.0, lo < 0.0), clamp(-lo / (hi - lo), 0.0, 1.0), hi > lo);
    let u0 = max(lo, 0.0);
    let x = (max(hi, 0.0) - u0) / f;
    let tail = select(1.0 - 0.5 * x, (1.0 - exp(-x)) / x, x > 1e-3);
    return sky.mist.x * t_m * (below + (1.0 - below) * exp(-u0 / f) * tail);
}

// The aerial-perspective volume (sky_aerial.wgsl, ADR-0030): the prelude's AERIAL_XY x
// AERIAL_XY froxels over view 0's frustum by AERIAL_XY depth slices, slice k ending at
// AERIAL_DEPTH_KM ((k + 1) / AERIAL_XY)^2; an atlas whose slice k spans x from AERIAL_XY k.
const AERIAL_DEPTH_KM: f32 = 32.0;

// Maximum distance in metres integrated by the quarter-res near volumetric shaft pass
// (`sky_shaft` in sky_aerial.wgsl, Plan 0155 Phase 3) and the f16 pack scale that keeps
// low-haze near beams above f16 subnormal floor without clipping high haze.
const SHAFT_MAX_M: f32 = 64.0;
const SHAFT_PACK_SCALE: f32 = 64.0;

fn shaft_max_vox() -> f32 {
    return SHAFT_MAX_M / max(sky.voxel_size, 1e-4);
}

// The unit direction through view 0 at `u` in [0, 1]^2 (`pixel_ray_offset`'s arithmetic).
fn aerial_dir(u: vec2<f32>) -> vec3<f32> {
    let v = params.views[0];
    let hv = (v.tan_up + v.tan_down) * 0.5;
    let cv = (v.tan_up - v.tan_down) * 0.5;
    let nx = u.x * v.unit_scale - v.unit_offset;
    let ny = u.y * 2.0 - 1.0;
    return normalize(v.fwd + v.right * (nx * hv * v.aspect) - v.up * (ny * hv - cv));
}

// Where unit direction `d` lands in view 0, `aerial_dir`'s inverse, clamped to [0, 1]^2: a
// direction outside the view reads its edge.
fn aerial_uv(d: vec3<f32>) -> vec2<f32> {
    let v = params.views[0];
    let z = max(dot(d, v.fwd), 1e-4);
    let hv = (v.tan_up + v.tan_down) * 0.5;
    let cv = (v.tan_up - v.tan_down) * 0.5;
    let nx = dot(d, v.right) / (z * hv * v.aspect);
    let ny = (cv - dot(d, v.up) / z) / hv;
    return clamp(vec2<f32>((nx + v.unit_offset) / v.unit_scale, ny * 0.5 + 0.5), vec2<f32>(0.0), vec2<f32>(1.0));
}

// Slice `k` of the volume `vol` at `uv`, bilinear within the slice, clamped at its edges.
fn aerial_tap(vol: texture_2d<f32>, uv: vec2<f32>, k: u32) -> vec4<f32> {
    let n = i32(AERIAL_XY);
    let p = uv * f32(n) - 0.5;
    let f = p - floor(p);
    var out = vec4<f32>(0.0);
    for (var i = 0; i < 4; i++) {
        let o = vec2<i32>(i & 1, i >> 1);
        let q = clamp(vec2<i32>(floor(p)) + o, vec2<i32>(0), vec2<i32>(n - 1));
        let w = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        out += w * textureLoad(vol, vec2<i32>(q.x + i32(k) * n, q.y), 0);
    }
    return out;
}

// The volume's term at `uv` and `t_m` metres from the camera: the in-scattered light times
// `sky.view_scale` in rgb and the mean transmittance in a, linear in the slice coordinate
// `AERIAL_XY sqrt(t / depth)` between the camera's (none, 1) and the slices' ends; past the
// last slice, the last slice's.
fn aerial_at(vol: texture_2d<f32>, uv: vec2<f32>, t_m: f32) -> vec4<f32> {
    let n = AERIAL_XY;
    let s = sqrt(max(t_m, 0.0) / (AERIAL_DEPTH_KM * 1000.0)) * f32(n);
    if (s >= f32(n)) {
        return aerial_tap(vol, uv, n - 1u);
    }
    let k = u32(floor(s));
    if (k == 0u) {
        return mix(vec4<f32>(0.0, 0.0, 0.0, 1.0), aerial_tap(vol, uv, 0u), s * s);
    }
    let lo = aerial_tap(vol, uv, k - 1u);
    return mix(lo, aerial_tap(vol, uv, k), s - floor(s));
}
