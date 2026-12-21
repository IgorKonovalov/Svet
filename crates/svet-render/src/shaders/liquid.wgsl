// Optical liquid shading pass (ADR-0029): exact unpolarized dielectric Fresnel, sky
// reflection, metric Beer-Lambert depth absorption and single-scattered ambient in-scatter.
// Runs between `gather` and `composite` only on worlds that hold a `LIQUID` material row.
//
// Bindings, group 2:
//   0  texture_2d<f32>   hit_pos_in      the hit pass's rgba32float position + t
//   1  texture_2d<u32>   hit_info_in     the hit pass's rgba16uint normal, material, flags
//   2  storage, read     liquid_rec_in   per-pixel liquid record (`array<vec4<u32>>`, 16 B/px)
//   3  texture_2d<f32>   irradiance_in   the filtered (or unfiltered) irradiance at each hit
//   4  texture_2d<f32>   direct_acc_in   the temporal pass's accumulated direct part
//   5  texture_2d<f32>   vis_in          this frame's visibility samples
//   6  texture_2d<f32>   pair_in         this frame's visibility pair
//   7  texture_2d<f32>   indirect_in     the probe gather's indirect irradiance
//   8  storage, read     sky_e           `E_sky` per direction
//   9  storage texture   liquid_add_out  rgba16float: pre-exposed reflected + in-scatter rgb
//  10  storage texture   liquid_mul_out  rgba16float: `(1 - F) * T` rgb, surface `t` in a
//                                        (`-1.0` on dry pixels)

@group(2) @binding(0) var hit_pos_in: texture_2d<f32>;
@group(2) @binding(1) var hit_info_in: texture_2d<u32>;
@group(2) @binding(2) var<storage, read> liquid_rec_in: array<vec4<u32>>;
@group(2) @binding(3) var irradiance_in: texture_2d<f32>;
@group(2) @binding(4) var direct_acc_in: texture_2d<f32>;
@group(2) @binding(5) var vis_in: texture_2d<f32>;
@group(2) @binding(6) var pair_in: texture_2d<f32>;
@group(2) @binding(7) var indirect_in: texture_2d<f32>;
@group(2) @binding(8) var<storage, read> sky_e: array<vec4<f32>, 6>;
@group(2) @binding(9) var liquid_add_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(10) var liquid_mul_out: texture_storage_2d<rgba16float, write>;

// Exact unpolarized dielectric Fresnel reflectance from medium `eta_i` into `eta_t` at
// incident cosine `cos_i_in` (returns 1.0 under total internal reflection).
fn liquid_fresnel(cos_i_in: f32, eta_i: f32, eta_t: f32) -> f32 {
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

// Pre-exposed filtered irradiance at pixel `q` (same assembly as `composite.wgsl`).
fn liquid_floor_irradiance(q: vec2<i32>, rec: HitRecord, ex: f32) -> vec3<f32> {
    let v = textureLoad(irradiance_in, q, 0);
    var e = v.xyz;
    if ((params.lighting & LIGHTING_FILTER_OFF) != 0u || v.w < 0.0) {
        e += textureLoad(direct_acc_in, q, 0).xyz;
        e += sky_pair_term(sky_e, textureLoad(pair_in, q, 0).x, textureLoad(vis_in, q, 0).a, rec.n)
            * light_ramp_far(rec);
    }
    if ((params.lighting & LIGHTING_INDIRECT) != 0u) {
        e += textureLoad(indirect_in, q, 0).xyz * ex;
    }
    return max(e, vec3<f32>(0.0));
}

@compute @workgroup_size(8, 8, 1)
fn liquid(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.size.x || gid.y >= params.size.y) {
        return;
    }
    let px = vec2<i32>(gid.xy);
    let idx = gid.y * params.size.x + gid.x;
    let lrec = unpack_liquid_rec(liquid_rec_in[idx]);
    if (!lrec.present) {
        textureStore(liquid_add_out, px, vec4<f32>(0.0));
        textureStore(liquid_mul_out, px, vec4<f32>(1.0, 1.0, 1.0, -1.0));
        return;
    }
    let ray = pixel_ray(gid.xy);
    let d = ray.d;
    let p_s = ray.o + d * lrec.t_s;
    let ex = exposure_now();
    let m = lrec.material;
    let ior = liquid_ior(m);
    let sigma_a = liquid_absorption_m(m);
    let sigma_s = liquid_scattering_m(m);
    let l_m = max(lrec.span_vox * params.voxel_size, 0.0);

    var fresnel = 0.0;
    var l_refl = vec3<f32>(0.0);
    if (!lrec.submerged) {
        let cos_i = clamp(dot(-d, lrec.n), 0.0, 1.0);
        fresnel = liquid_fresnel(cos_i, 1.0, ior);
        let r_dir = normalize(reflect(d, lrec.n));
        if (sky_on()) {
            l_refl = sky_radiance(r_dir);
        }
    }

    let sigma_t = sigma_a + vec3<f32>(sigma_s);
    let tr = exp(-sigma_t * l_m);

    var inscatter = vec3<f32>(0.0);
    if (sigma_s > 0.0) {
        var e_amb = vec3<f32>(0.0);
        if (lrec.floor_found) {
            let rec = unpack_hit(textureLoad(hit_pos_in, px, 0), textureLoad(hit_info_in, px, 0));
            e_amb = liquid_floor_irradiance(px, rec, ex);
        } else if (sky_on()) {
            e_amb = (sky_open_irradiance_in(sky_e, 5u) + key_light_at(p_s, vec3<f32>(0.0, 0.0, 1.0))) * ex;
        }
        let scatter_albedo = clamp(materials[m * 4u].xyz, vec3<f32>(0.0), vec3<f32>(1.0))
            * (vec3<f32>(sigma_s) / max(sigma_t, vec3<f32>(1e-6)));
        inscatter = scatter_albedo * (e_amb * (1.0 / PI)) * (vec3<f32>(1.0) - tr);
    }

    let add_rgb = clamp(
        fresnel * l_refl * ex + (1.0 - fresnel) * inscatter,
        vec3<f32>(0.0),
        vec3<f32>(HDR_MAX),
    );
    let mul_rgb = (1.0 - fresnel) * tr;
    textureStore(liquid_add_out, px, vec4<f32>(add_rgb, 0.0));
    textureStore(liquid_mul_out, px, vec4<f32>(mul_rgb, min(lrec.t_s, 65504.0)));
}
