// World-snapped 512 x 512 Beer Shadow Map (`cloud_bsm`, ADR-0030, Plan 0187).
// Compiled after `common.wgsl`, `sky_atmosphere.wgsl`, `sky.wgsl` and `clouds_common.wgsl`.
// Marches along `-clouds.bsm_dir.xyz` through the cumulus shell `[base_m, top_m]` over an
// orthographic `8 km` light-space window snapped to integer texel increments around the camera,
// storing `(front_alt_m, mean_ext, opt_span_m, total_T)` in `rgba16float`.
//
// Bindings, group 2:
//   0  texture_3d<f32>      bsm_base_noise    128^3 mipped Perlin-Worley/Worley base volume
//   1  texture_3d<f32>      bsm_detail_noise  32^3 mipped Worley detail volume
//   2  storage texture 2d   bsm_out           512 x 512 rgba16float Beer Shadow Map

@group(2) @binding(0) var bsm_base_noise: texture_3d<f32>;
@group(2) @binding(1) var bsm_detail_noise: texture_3d<f32>;
@group(2) @binding(2) var bsm_out: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(8, 8, 1)
fn cloud_bsm(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(bsm_out);
    if (gid.x >= dims.x || gid.y >= dims.y) {
        return;
    }
    let px = vec2<i32>(gid.xy);
    if (!clouds_bsm_active() || !clouds_cumulus_active()) {
        textureStore(bsm_out, px, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }

    let dir = clouds.bsm_dir.xyz;
    let key_z = max(dir.z, 0.02);
    let base_m = clouds.shell.z;
    let top_m = max(clouds.bsm_dir.w, base_m + 100.0);
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(dims);
    let u_m = clouds.bsm_origin.x + (uv.x - 0.5) * clouds.bsm_origin.z;
    let v_m = clouds.bsm_origin.y + (uv.y - 0.5) * clouds.bsm_origin.z;
    let right = clouds.bsm_right.xyz;
    let up = clouds.bsm_up.xyz;
    let base_pt = right * u_m + up * v_m;

    // Exact ray span from cloud shell top down to cloud shell base along `-dir`.
    let s_top = (top_m - base_pt.z) / key_z;
    let ray_span = min((top_m - base_m) / key_z, 28000.0);
    let p_top = base_pt + dir * s_top;

    const N_STEPS: u32 = 8u;
    let ds = ray_span / f32(N_STEPS);
    var front_alt_m = 0.0;
    var back_alt_m = 0.0;
    var found = false;
    var tau = 0.0;

    for (var i = 0u; i < N_STEPS; i++) {
        let dist = (f32(i) + 0.5) * ds;
        let q = p_top - dir * dist;
        let sigma = cloud_density_at(q, bsm_base_noise, bsm_detail_noise, 2, false);
        if (sigma > 1e-4) {
            if (!found) {
                found = true;
                front_alt_m = min(q.z + 0.5 * ds * key_z, top_m);
            }
            back_alt_m = max(q.z - 0.5 * ds * key_z, base_m);
            tau += sigma * ds;
            if (tau > 7.0) {
                break;
            }
        }
    }

    if (!found || tau <= 1e-4) {
        textureStore(bsm_out, px, vec4<f32>(0.0, 0.0, 0.0, 1.0));
        return;
    }

    // Soften raw optical depth slightly to approximate forward multiple scattering in ground
    // shadows so dense clouds cast rich soft shadows without clipping to unnatural pitch black.
    let eff_tau = min(tau * 0.58, 4.0);
    let total_t = clamp(exp(-eff_tau), 0.02, 1.0);
    let opt_span_m = max(front_alt_m - back_alt_m, 25.0);
    let mean_ext = clamp(eff_tau / opt_span_m, 0.0, 1.0);
    textureStore(
        bsm_out,
        px,
        vec4<f32>(
            clamp(front_alt_m, 0.0, 65000.0),
            mean_ext,
            clamp(opt_span_m, 1.0, 65000.0),
            total_t,
        ),
    );
}
