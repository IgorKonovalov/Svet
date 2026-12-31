// Probe ray-tracing dispatch (`probe_trace`, ADR-0023), separated from `probe_update.wgsl` so
// `probe_blend` compiles without `MIRROR_WGSL` or `WALK_WGSL` (Plan 0218 Phase 4).
//
// Compiled after `walk.wgsl`, `light.wgsl`, `weather.wgsl`, `probe_gather.wgsl` and
// `probe_update.wgsl`, sharing group-3 probe bindings (`probe_gather.wgsl`) and update-list /
// Fibonacci ray helpers (`probe_update.wgsl`).

@compute @workgroup_size(64, 1, 1)
fn probe_trace(@builtin(workgroup_id) wg: vec3<u32>, @builtin(local_invocation_index) lane: u32) {
    let k = wg.x;
    if (k >= probe.updates || lane >= probe.rays || probe_idle(probe_scratch[k])) {
        return;
    }
    let slot = probe_scratch[k] & SLOT_MASK;
    let w = slot_probe(slot);
    let o = probe_position(w);
    let d = probe_ray_dir(lane);
    let h = march(o, d, BIG, false);
    var radiance = vec3<f32>(0.0);
    var dist = PROBE_MISS_DISTANCE * f32(probe.spacing);
    if (h.found) {
        if (h.axis < 0) {
            dist = -1.0;
        } else {
            dist = h.t;
            let p = o + d * h.t;
            let n = shadow_normal(d, h);
            // `light_lit` is a light's radiance times the cosine over d^2 inside its direct
            // reach: PI of it is the irradiance convention the light pass's direct part
            // carries. Every light with LIGHT_BOUNCE set adds its term times its colour (a
            // white light's term exactly, as the lamp alone did).
            var e = vec3<f32>(0.0);
            for (var i = 0u; i < lights.count; i++) {
                let li = lights.l[i];
                if ((li.flags & LIGHT_BOUNCE) != 0u) {
                    e += PI * light_lit(li, p, n, n) * li.color;
                }
            }
            var albedo = materials[h.material * 4u].xyz;
            if (weather_active() && weather.moisture.w > 0.0) {
                let sky_open = weather_fall_sample(p, n).x;
                if (sky_open > 0.0) {
                    let n_slope = gradient27_normal(h, n);
                    albedo = weather_shade_albedo(
                        albedo,
                        h.material,
                        p,
                        n_slope,
                        false,
                        false,
                        sky_open,
                        sky_open,
                        0.0,
                    );
                }
            }
            radiance = albedo * (1.0 / PI) * e;
        }
    }
    let at = ray_word(k, lane);
    probe_scratch[at] = pack_half2(radiance.xy);
    probe_scratch[at + 1u] = pack_half2(vec2<f32>(radiance.z, dist));
}
