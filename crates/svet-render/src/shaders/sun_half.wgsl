// Portable half-resolution 3D sun visibility pass (ADR-0122, Plan 0156 Phase 2): traces
// `sun_visibility_3d` on every `(2x, 2y)` pixel in a compact half-resolution dispatch so
// wave64 GPUs (RADV RENOIR) keep full SIMD occupancy. `shade.wgsl` upsamples with a depth-
// and-normal bilateral filter when `LIGHTING2_SUN_HALF_RES` is set.
//
// Bindings, group 2:
//   0  texture_2d<f32>   hit_pos_in     the hit pass's rgba32float position + t
//   1  texture_2d<u32>   hit_info_in    the hit pass's rgba16uint normal, material, flags
//   2  storage texture   sun_half_out   rgba8unorm: rgb = sun transmittance in [0, 1]^3
//                                       (ADR-0121), a = 1 when traced on a sun-facing hit else 0

@group(2) @binding(0) var hit_pos_in: texture_2d<f32>;

@group(2) @binding(1) var hit_info_in: texture_2d<u32>;

@group(2) @binding(2) var sun_half_out: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(8, 8)
fn sun_half(@builtin(global_invocation_id) gid: vec3<u32>) {
    let half_w = (params.size.x + 1u) >> 1u;
    let half_h = (params.size.y + 1u) >> 1u;
    if (gid.x >= half_w || gid.y >= half_h || view_mode() != VIEW_SHADED) {
        return;
    }
    let px_u = vec2<u32>(gid.x * 2u, gid.y * 2u);
    let px = vec2<i32>(px_u);
    let rec = unpack_hit(textureLoad(hit_pos_in, px, 0), textureLoad(hit_info_in, px, 0));
    var out = vec4<f32>(0.0);
    if (rec.found && (params.flags & FLAG_CUTAWAY) == 0u) {
        shadow_scale = entity_shadow_scale(rec);
        let ray = pixel_ray(px_u);
        let ns = shadow_normal_of(rec, ray.d);
        set_ray_lift(rec, params.views[view_of(px_u)]);
        let kv3 = sun_visibility_3d(rec, ns);
        if (kv3.x >= 0.0) {
            out = vec4<f32>(kv3.xyz, 1.0);
        }
    }
    textureStore(sun_half_out, vec2<i32>(gid.xy), out);
}
