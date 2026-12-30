// Tier 2 toroidal 2.5D heightfield far skirt (`ADR-0142`, `Plan 0202`):
// ray-marches four nested camera-centered `320 x 320` `Rg32Uint` rings (`16..128 m` cells out
// to `20.2 km`) behind `L5` across `[far_limit - overlap, max_dist]` with planetary curvature
// drop `-d^2 / (2 R_earth)` matching `sky.bottom_radius`, central-difference macro normals,
// 6-tap heightfield sun self-shadowing, `E_sky` skylight, weather snow/wetness parity,
// Beer-Lambert deep water + Fresnel sky reflection, `0..32 km` `sky_aerial` transmittance and
// inscatter, and `Plan 0187` `cloud_bsm` transmittance when active.
//
// Compiled after the prelude, `common.wgsl`, `hitrec.wgsl`, `sky_atmosphere.wgsl`, `sky.wgsl`,
// `clouds_common.wgsl`, and `weather.wgsl`.
//
// Bindings, group 1 (`Group::CloudsBsm`):
//   0  uniform          clouds         CloudUniform (`clouds_common.wgsl`)
//   1  texture_2d<f32>  cloud_bsm_in   512 x 512 world-snapped Beer Shadow Map
//
// Bindings, group 2:
//   0  texture_2d_array<u32>  skirt_rings  4 x 320 x 320 Rg32Uint toroidal heightfield rings
//   1  uniform                skirt        FarSkirtUniform (ring origins/cells, range, bounds)
//   2  texture_2d<f32>        hit_pos_in   primary hit buffer (`w = t` in voxels, `BIG` miss)
//   3  texture_2d<u32>        hit_info_in  primary hit flags (`w & HIT_FOUND`)
//   4  texture_2d<f32>        aerial_in    32^3 `sky_aerial` volume atlas (`0..32 km`)
//   5  uniform                sky_e        `E_sky` per direction (`array<vec4<f32>, 6>`)
//   6  storage texture 2d     skirt_out    rgba16float: pre-exposed skirt radiance in rgb,
//                                          hit distance `t_km` in a (`0.0` on miss / skipped)
//   7  texture_2d<u32>        water_tints  wrapped 4-corner chunk water tints (clamped at edge
//                                          to match `liquid.wgsl` pelagic/river tint across L5)

struct FarSkirtUniform {
    // Per ring (0..3): (origin_x_cell, origin_y_cell, cell_voxels, res).
    rings: array<vec4<i32>, 4>,
    // (far_limit_vox, overlap_vox, max_dist_vox, voxel_size_m).
    range: vec4<f32>,
    // (max_surface_z_vox, min_surface_z_vox, 0.0, 0.0).
    bounds: vec4<f32>,
    // (active, 0, 0, 0).
    flags: vec4<u32>,
};

@group(1) @binding(1) var cloud_bsm_in: texture_2d<f32>;

@group(2) @binding(0) var skirt_rings: texture_2d_array<u32>;
@group(2) @binding(1) var<uniform> skirt: FarSkirtUniform;
@group(2) @binding(2) var hit_pos_in: texture_2d<f32>;
@group(2) @binding(3) var hit_info_in: texture_2d<u32>;
@group(2) @binding(4) var aerial_in: texture_2d<f32>;
@group(2) @binding(5) var<uniform> sky_e: array<vec4<f32>, 6>;
@group(2) @binding(6) var skirt_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(7) var water_tints: texture_2d<u32>;

// Decodes 8-bit liquid depth code back to voxels (`0..=192` exact, quadratic tail to 4161).
fn skirt_decode_depth(code: u32) -> f32 {
    if (code <= 192u) {
        return f32(code);
    }
    let d = f32(code - 192u);
    return 192.0 + d * d;
}

// Planetary radius in metres (`sky.bottom_radius` in km when sky is on, else Earth 6360 km).
fn skirt_earth_radius_m() -> f32 {
    let r_km = select(6360.0, max(sky.bottom_radius, 10.0), sky_on() && sky.bottom_radius > 0.0);
    return r_km * 1000.0;
}

// Planetary curvature drop `-d^2 / (2 R_earth)` in voxels at horizontal offset `rel_xy` (voxels).
fn skirt_curvature_drop_vox(rel_xy: vec2<f32>, vox_m: f32, inv_two_r_m: f32) -> f32 {
    let d2_vox = dot(rel_xy, rel_xy);
    return (d2_vox * vox_m) * inv_two_r_m;
}

// Selects the finest ring `0..3` whose valid bilinear interior covers world voxel `xy`, or `-1`.
fn skirt_ring_for(xy: vec2<f32>) -> i32 {
    for (var r = 0; r < 4; r++) {
        let ring = skirt.rings[r];
        let cell_f = xy / f32(ring.z) - 0.5;
        let lo = vec2<f32>(ring.xy) + 1.5;
        let hi = vec2<f32>(ring.xy + ring.w) - 2.5;
        if (all(cell_f >= lo) && all(cell_f <= hi)) {
            return r;
        }
    }
    return -1;
}

// Loads toroidal cell `g` from ring `r`.
fn skirt_load_cell(r: i32, g: vec2<i32>) -> vec2<u32> {
    let res = skirt.rings[r].w;
    let tx = ((g.x % res) + res) % res;
    let ty = ((g.y % res) + res) % res;
    return textureLoad(skirt_rings, vec2<i32>(tx, ty), r, 0).xy;
}

// Bilinear surface top-face height (voxels, `surface_z + 1` matching L5 voxel tops) in ring `r`.
fn skirt_height(r: i32, xy: vec2<f32>) -> f32 {
    let cell = f32(skirt.rings[r].z);
    let cell_f = xy / cell - 0.5;
    let g0 = vec2<i32>(floor(cell_f));
    let f = cell_f - vec2<f32>(g0);
    let h00 = f32(bitcast<i32>(skirt_load_cell(r, g0).x));
    let h10 = f32(bitcast<i32>(skirt_load_cell(r, g0 + vec2<i32>(1, 0)).x));
    let h01 = f32(bitcast<i32>(skirt_load_cell(r, g0 + vec2<i32>(0, 1)).x));
    let h11 = f32(bitcast<i32>(skirt_load_cell(r, g0 + vec2<i32>(1, 1)).x));
    return mix(mix(h00, h10, f.x), mix(h01, h11, f.x), f.y) + 1.0;
}

// Nearest packed texel in ring `r` at world voxel `xy`.
fn skirt_nearest(r: i32, xy: vec2<f32>) -> vec2<u32> {
    let cell = f32(skirt.rings[r].z);
    let g = vec2<i32>(floor(xy / cell));
    return skirt_load_cell(r, g);
}

struct SkirtMats {
    albedo: vec3<f32>,
    emission: vec3<f32>,
};

// Cheap zero-texture 2D lattice hash in [-1, 1] for organic far-skirt albedo boundary breakup.
fn skirt_hash2(p: vec2<i32>, salt: u32) -> f32 {
    var h = bitcast<u32>(p.x) * 0x27d4eb2du ^ bitcast<u32>(p.y) * 0x165667b1u ^ salt;
    h = (h ^ (h >> 15u)) * 0x85ebca6bu;
    h = h ^ (h >> 13u);
    return f32(h & 0xFFFFu) * (2.0 / 65535.0) - 1.0;
}

// Smooth bilinear value noise in [-1, 1] over integer lattice `q`.
fn skirt_vnoise2(q: vec2<f32>, salt: u32) -> f32 {
    let i = vec2<i32>(floor(q));
    let f = q - vec2<f32>(i);
    let u = f * f * (3.0 - 2.0 * f);
    let a = skirt_hash2(i, salt);
    let b = skirt_hash2(i + vec2<i32>(1, 0), salt);
    let c = skirt_hash2(i + vec2<i32>(0, 1), salt);
    let d = skirt_hash2(i + vec2<i32>(1, 1), salt);
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// 2-octave world-XY organic perturbation in cell units (`+-0.35` cell width at ~12 m and ~4 m
// wavelengths, modulated by slope steepness `1.0 - n.z`) so 64 m grid boundaries between snow
// and rock on steep 4..20 km faces break up into natural alpine chutes with zero grid squares.
fn skirt_albedo_warp_cells(xy_m: vec2<f32>, steep: f32) -> vec2<f32> {
    let q0 = xy_m * (1.0 / 12.0);
    let q1 = xy_m * (1.0 / 4.0);
    let wx = 0.65 * skirt_vnoise2(q0, 0x9e3779b9u) + 0.35 * skirt_vnoise2(q1, 0x7f4a7c15u);
    let wy = 0.65 * skirt_vnoise2(q0 + vec2<f32>(17.3, -9.1), 0x517cc1b7u)
        + 0.35 * skirt_vnoise2(q1 + vec2<f32>(-11.7, 23.4), 0x2c1b3c6du);
    return vec2<f32>(wx, wy) * (0.35 * clamp(steep, 0.0, 1.0));
}

// Bilinearly blends the 4 cell-corner solid material albedos and emissions in ring `r` at
// world voxel `xy` on the same `(g0, f)` cell-center lattice as `skirt_height`, perturbed by
// `warp_cells` (clamped inside ring `r`'s valid interior) so `4..20 km` mountain slopes have
// smooth, organic material transitions without rectangular texel-snap patches or grid diamonds.
fn skirt_bilinear_mats(r: i32, xy: vec2<f32>, warp_cells: vec2<f32>) -> SkirtMats {
    let ring = skirt.rings[r];
    let cell = f32(ring.z);
    let lo = vec2<f32>(ring.xy) + 1.0;
    let hi = vec2<f32>(ring.xy + ring.w) - 2.001;
    let cell_f = clamp(xy / cell - 0.5 + warp_cells, lo, hi);
    let g0 = vec2<i32>(floor(cell_f));
    let f = clamp(cell_f - vec2<f32>(g0), vec2<f32>(0.0), vec2<f32>(1.0));
    let m00 = skirt_load_cell(r, g0).y & 0xFFFu;
    let m10 = skirt_load_cell(r, g0 + vec2<i32>(1, 0)).y & 0xFFFu;
    let m01 = skirt_load_cell(r, g0 + vec2<i32>(0, 1)).y & 0xFFFu;
    let m11 = skirt_load_cell(r, g0 + vec2<i32>(1, 1)).y & 0xFFFu;
    let a00 = materials[m00 * 4u].xyz;
    let a10 = materials[m10 * 4u].xyz;
    let a01 = materials[m01 * 4u].xyz;
    let a11 = materials[m11 * 4u].xyz;
    let e00 = emission_of(m00);
    let e10 = emission_of(m10);
    let e01 = emission_of(m01);
    let e11 = emission_of(m11);
    return SkirtMats(
        mix(mix(a00, a10, f.x), mix(a01, a11, f.x), f.y),
        mix(mix(e00, e10, f.x), mix(e01, e11, f.x), f.y),
    );
}

// Central-difference macro terrain normal in ring `r` at world voxel `xy`.
fn skirt_normal(r: i32, xy: vec2<f32>) -> vec3<f32> {
    let step = f32(skirt.rings[r].z);
    let hx_p = skirt_height(r, xy + vec2<f32>(step, 0.0));
    let hx_n = skirt_height(r, xy - vec2<f32>(step, 0.0));
    let hy_p = skirt_height(r, xy + vec2<f32>(0.0, step));
    let hy_n = skirt_height(r, xy - vec2<f32>(0.0, step));
    let dz_dx = (hx_p - hx_n) / (2.0 * step);
    let dz_dy = (hy_p - hy_n) / (2.0 * step);
    return normalize(vec3<f32>(-dz_dx, -dz_dy, 1.0));
}

// Border-clamped 4-corner chunk water tint lookup matching `liquid.wgsl::sample_water_tint`.
fn skirt_sample_water_tint(p_xy: vec2<f32>) -> vec4<f32> {
    let g = p_xy / 64.0;
    let dims = vec2<i32>(textureDimensions(water_tints));
    if (any(dims <= vec2<i32>(0))) {
        return vec4<f32>(1.0);
    }
    let tmin = params.window_min.xy + (params.window_size.xy / 2) - (dims / 2);
    let tmax = tmin + dims - vec2<i32>(1);
    let gc = clamp(g, vec2<f32>(tmin), vec2<f32>(tmax) + vec2<f32>(0.9999));
    let c = clamp(vec2<i32>(floor(gc)), tmin, tmax);
    let wr = ((c % dims) + dims) % dims;
    let packed = textureLoad(water_tints, wr, 0);
    let c00 = unpack4x8unorm(packed.x);
    let c10 = unpack4x8unorm(packed.y);
    let c01 = unpack4x8unorm(packed.z);
    let c11 = unpack4x8unorm(packed.w);
    let f = clamp(gc - vec2<f32>(c), vec2<f32>(0.0), vec2<f32>(1.0));
    return mix(mix(c00, c10, f.x), mix(c01, c11, f.x), f.y);
}

// Exact unpolarized dielectric Fresnel reflectance (matching `liquid.wgsl::liquid_fresnel`).
fn skirt_fresnel(cos_i_in: f32, eta_i: f32, eta_t: f32) -> f32 {
    let cos_i = clamp(cos_i_in, 0.0, 1.0);
    let sin2_i = max(1.0 - cos_i * cos_i, 0.0);
    let eta = eta_i / max(eta_t, 1e-4);
    let sin2_t = eta * eta * sin2_i;
    if (sin2_t >= 1.0) {
        return 1.0;
    }
    let cos_t = sqrt(max(1.0 - sin2_t, 0.0));
    let r_par = (eta_t * cos_i - eta_i * cos_t) / max(eta_t * cos_i + eta_i * cos_t, 1e-7);
    let r_perp = (eta_i * cos_i - eta_t * cos_t) / max(eta_i * cos_i + eta_t * cos_t, 1e-7);
    return clamp(0.5 * (r_par * r_par + r_perp * r_perp), 0.0, 1.0);
}

// Upper-column Beer-Lambert single-scattered ambient + sun in-scatter (matching `liquid.wgsl`).
fn skirt_water_inscatter(
    albedo_w: vec3<f32>,
    sigma_a: vec3<f32>,
    sigma_s: f32,
    sigma_t: vec3<f32>,
    e_surf_sky: vec3<f32>,
    e_surf_sun: vec3<f32>,
    l_m: f32,
    cos_t: f32,
) -> vec3<f32> {
    if (sigma_s <= 0.0 || l_m <= 0.0) {
        return vec3<f32>(0.0);
    }
    let s_sky = sigma_t + sigma_a * (cos_t / 0.7);
    let i_sky = (vec3<f32>(1.0) - exp(-s_sky * l_m)) / max(s_sky, vec3<f32>(1e-6));
    var out = (sigma_s * albedo_w) * (e_surf_sky * (1.0 / PI)) * i_sky;
    if (any(e_surf_sun > vec3<f32>(0.0)) && sky.key_dir.z > 0.0) {
        let s_sun = sigma_t + sigma_a * (cos_t / max(sky.key_dir.z, 0.15));
        let i_sun = (vec3<f32>(1.0) - exp(-s_sun * l_m)) / max(s_sun, vec3<f32>(1e-6));
        out += (sigma_s * albedo_w) * (e_surf_sun * (1.0 / PI)) * i_sun;
    }
    return out;
}

// 6-tap geometric heightfield sun self-shadowing from `p_xy`, `surf_z_curved` along `key_dir`.
fn skirt_sun_shadow(
    cam_xy: vec2<f32>,
    p_xy: vec2<f32>,
    surf_z_curved: f32,
    base_cell: f32,
    vox_m: f32,
    inv_two_r_m: f32,
) -> f32 {
    if ((sky.flags & SKY_KEY) == 0u || sky.key_dir.z <= 0.0) {
        return 0.0;
    }
    let l = sky.key_dir;
    let mults = array<f32, 6>(1.0, 2.5, 6.0, 14.0, 32.0, 72.0);
    var vis = 1.0;
    for (var i = 0; i < 6; i++) {
        let s = base_cell * mults[i];
        let q_xy = p_xy + l.xy * s;
        let rq = skirt_ring_for(q_xy);
        if (rq < 0) {
            break;
        }
        let h_q = skirt_height(rq, q_xy) - skirt_curvature_drop_vox(q_xy - cam_xy, vox_m, inv_two_r_m);
        let ray_z = surf_z_curved + l.z * s;
        let diff = h_q - ray_z;
        if (diff > 0.0) {
            let penumbra = max(s * 0.06, base_cell * 0.35);
            vis = min(vis, clamp(1.0 - diff / penumbra, 0.0, 1.0));
            if (vis <= 0.0) {
                return 0.0;
            }
        }
    }
    return vis;
}

@compute @workgroup_size(8, 8, 1)
fn far_skirt(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.size.x || gid.y >= params.size.y) {
        return;
    }
    let px = vec2<i32>(gid.xy);
    if (skirt.flags.x == 0u) {
        textureStore(skirt_out, px, vec4<f32>(0.0));
        return;
    }

    let far_limit = max(skirt.range.x, 16.0);
    let overlap = min(skirt.range.y, far_limit * 0.5);
    let max_dist = max(skirt.range.z, far_limit + 16.0);
    let vox_m = max(skirt.range.w, 1e-4);
    let t_start = max(far_limit - overlap, 16.0);

    // Early-skip all pixels occluded by near geometry or L1..L5 inside `far_limit - overlap`.
    let hit_info = textureLoad(hit_info_in, px, 0);
    let hit_found = (hit_info.w & HIT_FOUND) != 0u;
    if (hit_found) {
        let hit_t = textureLoad(hit_pos_in, px, 0).w;
        if (hit_t < t_start) {
            textureStore(skirt_out, px, vec4<f32>(0.0));
            return;
        }
    }

    let ray = pixel_ray(gid.xy);
    let d = ray.d;
    let cam_xy = ray.o.xy;
    let cam_z = ray.o.z;

    // Early-skip open upper sky guaranteed above the highest surface top face in all 4 rings.
    let max_z = skirt.bounds.x + 1.0;
    if (d.z > 0.0) {
        let dz_top = max_z - cam_z;
        if (d.z * t_start > dz_top) {
            textureStore(skirt_out, px, vec4<f32>(0.0));
            return;
        }
    }

    let inv_two_r_m = 0.5 / skirt_earth_radius_m();
    var t = t_start;
    var t_prev = t_start;
    var hit = false;
    var hit_t = 0.0;

    // Coarse adaptive march across rings 0..3 with curvature drop `-d^2 / (2 R_earth)`.
    for (var step = 0u; step < 128u; step++) {
        if (t > max_dist) {
            break;
        }
        let rel_xy = d.xy * t;
        let p_xy = cam_xy + rel_xy;
        let r = skirt_ring_for(p_xy);
        if (r < 0) {
            break;
        }
        let drop = skirt_curvature_drop_vox(rel_xy, vox_m, inv_two_r_m);
        let ray_z = cam_z + d.z * t;
        if (d.z >= 0.0 && ray_z > max_z - drop + 1.0) {
            break;
        }
        let h_curved = skirt_height(r, p_xy) - drop;
        if (ray_z <= h_curved) {
            hit = true;
            if (step == 0u) {
                hit_t = t;
            } else {
                // 6-step bilinear bisection for crisp horizon silhouettes and ridge crests.
                var lo = t_prev;
                var hi = t;
                for (var b = 0; b < 6; b++) {
                    let mid = 0.5 * (lo + hi);
                    let m_rel = d.xy * mid;
                    let m_xy = cam_xy + m_rel;
                    let rm = skirt_ring_for(m_xy);
                    if (rm < 0) {
                        hi = mid;
                        continue;
                    }
                    let m_drop = skirt_curvature_drop_vox(m_rel, vox_m, inv_two_r_m);
                    let m_h = skirt_height(rm, m_xy) - m_drop;
                    if (cam_z + d.z * mid <= m_h) {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                hit_t = hi;
            }
            break;
        }
        t_prev = t;
        let cell = f32(skirt.rings[r].z);
        t += max(cell * 0.70, t * 0.022);
    }

    if (!hit) {
        textureStore(skirt_out, px, vec4<f32>(0.0));
        return;
    }

    let hit_rel = d.xy * hit_t;
    let hit_xy = cam_xy + hit_rel;
    let r_final = max(skirt_ring_for(hit_xy), 0);
    let cell_final = f32(skirt.rings[r_final].z);
    let drop_final = skirt_curvature_drop_vox(hit_rel, vox_m, inv_two_r_m);
    let surf_z = skirt_height(r_final, hit_xy);
    let surf_z_curved = surf_z - drop_final;
    let p_world_vox = vec3<f32>(hit_xy, surf_z);

    let packed = skirt_nearest(r_final, hit_xy);
    let solid_mat = packed.y & 0xFFFu;
    let liq_mat = (packed.y >> 12u) & 0xFFFu;
    let depth_code = (packed.y >> 24u) & 0xFFu;
    let is_water = liq_mat != 0u && depth_code != 0u;
    var n_surf = vec3<f32>(0.0, 0.0, 1.0);
    var mat_warp = vec2<f32>(0.0);
    if (!is_water) {
        n_surf = skirt_normal(r_final, hit_xy);
        mat_warp = skirt_albedo_warp_cells(hit_xy * vox_m, 1.0 - n_surf.z);
    }
    let bm = skirt_bilinear_mats(r_final, hit_xy, mat_warp);

    // 6-tap heightfield sun self-shadowing + Plan 0187 cloud BSM hook.
    var sun_vis = skirt_sun_shadow(cam_xy, hit_xy, surf_z_curved, cell_final, vox_m, inv_two_r_m);
    if (sun_vis > 0.0 && clouds_bsm_active()) {
        let p_m = cloud_world_m_from_voxel(p_world_vox, vox_m, clouds.bsm_right.w);
        sun_vis *= cloud_bsm_transmittance(cloud_bsm_in, p_m);
    }

    var l_surf = vec3<f32>(0.0);
    if (is_water) {
        let ior = liquid_ior(liq_mat);
        let tint = skirt_sample_water_tint(hit_xy);
        let clarity_scale = mix(2.0, 1.0, tint.a);
        let sigma_a = liquid_absorption_m(liq_mat) * clarity_scale;
        let sigma_s = liquid_scattering_m(liq_mat);
        let sigma_t = sigma_a + vec3<f32>(sigma_s);
        let n_w = vec3<f32>(0.0, 0.0, 1.0);
        let cos_i = clamp(dot(-d, n_w), 0.0, 1.0);
        let fresnel = skirt_fresnel(cos_i, 1.0, ior);
        var r_dir = normalize(reflect(d, n_w));
        if (r_dir.z < 0.005) {
            r_dir = normalize(vec3<f32>(r_dir.xy, 0.005));
        }
        var l_refl = vec3<f32>(0.0);
        if (sky_on()) {
            l_refl = sky_radiance(r_dir);
        }
        let sin2_t = (1.0 / (ior * ior)) * max(1.0 - cos_i * cos_i, 0.0);
        let cos_t = sqrt(max(1.0 - sin2_t, 0.05));
        let depth_m = skirt_decode_depth(depth_code) * vox_m;
        let col_l_m = depth_m / cos_t;
        let tr_w = exp(-sigma_t * col_l_m);
        var e_surf_sky = vec3<f32>(0.0);
        var e_surf_sun = vec3<f32>(0.0);
        if (sky_on()) {
            e_surf_sky = sky_open_irradiance_in(sky_e, 5u);
            if ((sky.flags & SKY_KEY) != 0u && sun_vis > 0.0 && sky.key_dir.z > 0.0) {
                e_surf_sun = sun_vis * key_light_at(p_world_vox, n_w);
            }
        }
        var e_bed = vec3<f32>(0.0);
        if (sky_on()) {
            e_bed += e_surf_sky * exp(-sigma_a * (depth_m / 0.7));
            if (any(e_surf_sun > vec3<f32>(0.0)) && sky.key_dir.z > 0.0) {
                e_bed += e_surf_sun * exp(-sigma_a * (depth_m / max(sky.key_dir.z, 0.15)));
            }
        }
        let c_bed = bm.albedo * (e_bed * (1.0 / PI)) + bm.emission;
        let albedo_w = clamp(materials[liq_mat * 4u].xyz * tint.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
        let insc = skirt_water_inscatter(
            albedo_w,
            sigma_a,
            sigma_s,
            sigma_t,
            e_surf_sky,
            e_surf_sun,
            col_l_m,
            cos_t,
        );
        l_surf = fresnel * l_refl + (1.0 - fresnel) * (insc + tr_w * c_bed);
    } else {
        let n = n_surf;
        var albedo = bm.albedo;
        if (weather_active()) {
            albedo = weather_shade_albedo(
                albedo,
                solid_mat,
                p_world_vox,
                n,
                false,
                false,
                1.0,
                1.0,
                0.0,
            );
        }
        let e_sun = key_light_at(p_world_vox, n) * sun_vis;
        let open_frac = clamp(0.5 * (1.0 + n.z), 0.0, 1.0);
        var e_sky = vec3<f32>(0.0);
        if (sky_on()) {
            e_sky = open_frac * sky_open_by_normal_in(sky_e, n);
        }
        l_surf = albedo * (e_sun + e_sky) * (1.0 / PI) + bm.emission;
    }

    let ex = exposure_now();
    var c = l_surf * ex;
    let t_m = hit_t * vox_m;
    if (sky_on() && (sky.flags & SKY_AERIAL) != 0u && (sky.flags & SKY_AERIAL_BRUTE) == 0u) {
        let ap = aerial_at(aerial_in, aerial_uv(d), t_m);
        c = c * ap.a + ap.xyz * (ex / sky.view_scale);
    }
    if ((params.flags & FLAG_FAR_LEVELS) != 0u) {
        c *= vec3<f32>(0.45, 1.0, 1.0);
    }
    c = clamp(c, vec3<f32>(0.0), vec3<f32>(65504.0));
    let t_km = clamp(t_m * 0.001, 1e-4, 65504.0);
    textureStore(skirt_out, px, vec4<f32>(c, t_km));
}
