// The light pass's entry (`shade`): at each lighting pixel's hit, read from the hit buffer,
// the list's lights and one emissive face (light.wgsl), the key light's directional sample
// and the sky rays (sky_light.wgsl). Compiled after light.wgsl, emissive.wgsl and the sky's
// modules.
//
// Bindings, group 2:
//   0  texture_2d<f32>   hit_pos_in      the hit pass's rgba32float position + t
//   1  texture_2d<u32>   hit_info_in     the hit pass's rgba16uint normal, material, flags
//   2  storage texture   irradiance_out  rgba16float: the irradiance E at the hit (light
//                                        per unit area arriving over the hemisphere of the
//                                        shading normal), this frame's emissive sample in rgb
//                                        (0 on a cube face, whose light the store holds),
//                                        pre-exposed (`exposure_now`, clamped at HDR_MAX); in a
//                                        1 at a fresh pixel, else 0; 0 on a miss. In the steps
//                                        view the list's shadow rays' counters instead (see
//                                        `shade`)
//   3  storage texture   direct_out      rgba16float: the direct part, the list's exact terms
//                                        each times its colour, and the key light's
//                                        sample (the sky's term is the temporal pass's), summed in rgb and their
//                                        luminance (`color_weight`) in a, pre-exposed and
//                                        clamped as above; 0 on a miss. In the steps view the
//                                        key light's shadow ray's counters instead (see
//                                        `shade`)
//   4  storage, read      light_store     the store (`bake::Store`, temporal.wgsl's `store`),
//                                        read for `sky_baked`
//   5  storage texture   vis_out         rgba8unorm: the sky rays' visibility sample (ADR-0070,
//                                        `sky_visibility_sample`) in r where the temporal
//                                        pass reads it (`sky_sample_read`, or a close unbaked
//                                        store face under `Params::history` bit 0, else 0), and
//                                        1 in a where the sky rays stand; 0 where none do (no
//                                        sky, `LIGHTING_HOOK_SKY_RAYS_OFF`, a miss, the cutaway, the steps
//                                        view, or a face with a fresh baked visibility,
//                                        `sky_baked`). The unified 3D sun visibility sample
//                                        (`sun_visibility_3d`, ADR-0122) in g and
//                                        `KEY_COVER` in b where the key light falls on the face,
//                                        else 0 in both; the key light is not in `direct_out`
//   6  storage texture   spec_out        rgba16float: pre-exposed view-dependent GGX specular
//                                        radiance from list lights, tinted key hits, and
//                                        environment / `Rich` glossy reflections (ADR-0128),
//                                        bypassing `temporal` and `atrous`; 0 on a miss or
//                                        pure matte (`roughness == 1, metallic == 0`)
//
@group(2) @binding(0) var hit_pos_in: texture_2d<f32>;

@group(2) @binding(1) var hit_info_in: texture_2d<u32>;

@group(2) @binding(2) var irradiance_out: texture_storage_2d<rgba16float, write>;

@group(2) @binding(3) var direct_out: texture_storage_2d<rgba16float, write>;

@group(2) @binding(4) var<storage, read> light_store: array<u32>;

@group(2) @binding(5) var vis_out: texture_storage_2d<rgba8unorm, write>;

@group(2) @binding(6) var spec_out: texture_storage_2d<rgba16float, write>;

// Geometric screen-space normal variance at `px` from immediate hit-buffer neighbours
// (Kaplanyan 2016, ADR-0128): filters `[2, 6]` smoothed normals and beveled voxel corners
// without injecting false variance across silhouette edges.
fn shade_normal_variance(px: vec2<i32>, n: vec3<f32>) -> f32 {
    let size = vec2<i32>(params.size);
    var dn_x = vec3<f32>(0.0);
    let qx = vec2<i32>(select(px.x - 1, px.x + 1, px.x + 1 < size.x), px.y);
    if (qx.x >= 0 && qx.x < size.x && qx.x != px.x) {
        let ix = textureLoad(hit_info_in, qx, 0);
        if ((ix.w & HIT_FOUND) != 0u) {
            let nx = octa16_decode(ix.xy);
            if (dot(nx, n) > 0.0) {
                dn_x = nx - n;
            }
        }
    }
    var dn_y = vec3<f32>(0.0);
    let qy = vec2<i32>(px.x, select(px.y - 1, px.y + 1, px.y + 1 < size.y));
    if (qy.y >= 0 && qy.y < size.y && qy.y != px.y) {
        let iy = textureLoad(hit_info_in, qy, 0);
        if ((iy.w & HIT_FOUND) != 0u) {
            let ny = octa16_decode(iy.xy);
            if (dot(ny, n) > 0.0) {
                dn_y = ny - n;
            }
        }
    }
    return min(0.25 * (dot(dn_x, dn_x) + dot(dn_y, dn_y)), 0.18);
}

// Single-walk probe of `light_store` for voxel `v` and face `face` (`params.store_origin` /
// `params.store_size`, Plan 0190 Phase 2): returns the chunk's block pointer (0 if absent),
// whether the cell's face holds a fresh (`VIS_BAKED && !SKY_STALE`) baked sky visibility, and
// whether the cell itself is `SKY_STALE`.
struct SkyStoreProbe {
    block: u32,
    face_baked: bool,
    cell_stale: bool,
};

fn sky_store_probe(v: vec3<i32>, face: u32) -> SkyStoreProbe {
    let shift = u32(params.store_origin.w);
    let per = 3u - shift;
    let c = vec3<i32>(v.x >> shift, v.y >> shift, v.z >> shift);
    let b = vec3<i32>(c.x >> per, c.y >> per, c.z >> per);
    let origin = params.store_origin.xyz;
    let size = params.store_size.xyz;
    let w = vec3<i32>(b.x >> 3u, b.y >> 3u, b.z >> 3u) - origin;
    if (any(w < vec3<i32>(0)) || any(w >= size)) {
        return SkyStoreProbe(0u, false, false);
    }
    let block = light_store[STORE_TABLE + u32(w.x + size.x * (w.y + size.y * w.z))] & TABLE_FIRST;
    if (block == 0u) {
        return SkyStoreProbe(0u, false, false);
    }
    let s = b & vec3<i32>(7);
    let dir = light_store[block + u32(s.x + 8 * (s.y + 8 * s.z))];
    if (dir == 0u) {
        return SkyStoreProbe(block, false, false);
    }
    let n = 1 << per;
    let l = c & vec3<i32>(n - 1);
    let sub = u32(l.x + n * (l.y + n * l.z));
    let cells = u32(n * n * n);
    let rec = block + (dir >> 11u) - BRICK_WORDS * cells + BRICK_WORDS * sub;
    let vis = light_store[rec + VIS_WORD + 1u];
    let stale = (vis & SKY_STALE) != 0u;
    let baked = !stale
        && ((light_store[rec + 6u] >> (16u + face)) & 1u) != 0u
        && (vis & VIS_BAKED) != 0u;
    return SkyStoreProbe(block, baked, stale);
}

// Whether the temporal pass reads this frame's sky sample (`vis_out`'s r) at hit `rec` in
// `view`: its `pair_step` takes the sample only where a light history is taken, so only where
// pair.wgsl's `light_history_at` holds (`Params::history` bit 0, and either an entity hit —
// which has no baked store sky — or a world hit whose far normal's weight is 1). Elsewhere the
// sky rays stand (`vis_out`'s a) with no ray drawn: the pass shows the pair's seed there.
fn sky_sample_read(rec: HitRecord, view: View) -> bool {
    return (params.history & 1u) != 0u
        && (rec.entity || far_normal_weight(view, rec.t) >= 1.0);
}

// Whether face `face` of a voxel whose cell holds no fresh baked visibility (`probe`) takes the
// no-record prior's sky visibility instead of the sky rays: its cell is not stale, under the
// `neighbor` or `chain` mode, and its chunk's own summary holds the direction baked under a sky
// and not SKY_STALE (no dig job is queued for the chunk), or LIGHTING_HOOK_COLUMN_PRIOR holds
// the column's answer, or the no-record prior holds its value where the summary is not
// SKY_STALE and the hit `p` lifted SEED_LIFT along the face normal `nf` is not under its own
// column's top (ADR-0118; a covered face takes the sky rays) or the pass draws no sky ray at
// the face (`drawn` false, walk.wgsl's `sky_ray_drawn`).
fn sky_chained(probe: SkyStoreProbe, face: u32, p: vec3<f32>, nf: vec3<f32>, drawn: bool) -> bool {
    let mode = (light_store[STORE_FLAGS] >> 2u) & 3u;
    if (mode == 0u || mode == 2u || probe.cell_stale) {
        return false;
    }
    if ((params.lighting & LIGHTING_HOOK_COLUMN_PRIOR) != 0u) {
        return true;
    }
    if (probe.block != 0u) {
        let rec = probe.block + STORE_SUMMARY_AT;
        let vis = light_store[rec + VIS_WORD + 1u];
        if ((vis & SKY_STALE) != 0u) {
            return false;
        }
        if (((light_store[rec + 6u] >> (16u + face)) & 1u) != 0u && (vis & VIS_BAKED) != 0u) {
            return true;
        }
    }
    return !drawn || !under_own_column(p + nf * SEED_LIFT);
}

@compute @workgroup_size(8, 8, 1)
fn shade(@builtin(global_invocation_id) gid: vec3<u32>) {
    // Uniform-control-flow read of `far` so llvmpipe shares its descriptor across lanes.
    if (far.levels > 3u) {
        return;
    }
    shade_px(gid);
}

// The light pass at lighting pixel `gid.xy`.
fn shade_px(gid: vec3<u32>) {
    let view = view_mode();
    if (gid.x >= params.size.x || gid.y >= params.size.y || (view != VIEW_SHADED && view != VIEW_STEPS)) {
        return;
    }
    let px = vec2<i32>(gid.xy);
    let rec = unpack_hit(textureLoad(hit_pos_in, px, 0), textureLoad(hit_info_in, px, 0));
    shadow_scale = entity_shadow_scale(rec);
    if (view == VIEW_STEPS) {
        // The cost of each hit's shadow rays toward the lights in reach, lit or not, in the
        // frame's shadow walk: their loop iterations, storage loads and pool loads summed
        // (unclamped), and in a the rays cast; 0 where none is cast.
        // The key light's 3D shadow walk (`sun_visibility_3d`, ADR-0122) where the key light
        // reaches the hit: its loop iterations, storage loads and pool loads, and 1 in a; 0 where
        // none is cast.
        var counts = vec4<f32>(0.0);
        var key = vec4<f32>(0.0);
        if (rec.found && (params.flags & FLAG_CUTAWAY) == 0u) {
            let ray = pixel_ray(gid.xy);
            let o = shadow_origin(rec.p, shadow_normal_of(rec, ray.d));
            var steps = 0u;
            var storage = 0u;
            var pool = 0u;
            var rays = 0u;
            for (var i = 0u; i < lights.count; i++) {
                let li = lights.l[i];
                if ((li.flags & LIGHT_ON) == 0u || (li.flags & LIGHT_SHADOWS) == 0u || !light_reaches(li, rec.p)) {
                    continue;
                }
                let to_light = li.pos - o;
                let dist = max(length(to_light), 1e-2);
                walk_steps = 0u;
                loads = 0u;
                shadowed_styled(o, to_light / dist, dist);
                steps += walk_steps;
                storage += counted_loads();
                pool += counted_pool_reads();
                rays += 1u;
            }
            counts = vec4<f32>(f32(steps), f32(storage), f32(pool), f32(rays));
            let ns = shadow_normal_of(rec, ray.d);
            if (any(key_light_at(rec.p, rec.n) > vec3<f32>(0.0))) {
                set_ray_lift(rec, params.views[view_of(gid.xy)]);
                walk_steps = 0u;
                loads = 0u;
                sun_visibility_3d(rec, ns);
                key = vec4<f32>(f32(walk_steps), f32(counted_loads()), f32(counted_pool_reads()), 1.0);
            }
        }
        textureStore(irradiance_out, px, counts);
        textureStore(direct_out, px, key);
        textureStore(vis_out, px, vec4<f32>(0.0));
        textureStore(spec_out, px, vec4<f32>(0.0));
        return;
    }
    // The direct part: rgb, and its luminance in w.
    var e = vec4<f32>(0.0);
    var emissive = vec3<f32>(0.0);
    var vis = vec4<f32>(0.0);
    var spec = vec3<f32>(0.0);
    entity_fresh = false;
    if (rec.found) {
        let ray = pixel_ray(gid.xy);
        let n = rec.n;
        if ((params.flags & FLAG_CUTAWAY) != 0u) {
            e = vec4<f32>(PI * (0.3 + 0.7 * (0.5 + 0.5 * n.z)));
        } else {
            let ns = shadow_normal_of(rec, ray.d);
            shadow_under_liquid = rec.under_liquid && (params.lighting2 & LIGHTING2_LIQUID) != 0u;
            shading_entity = rec.entity;
            let roughness = material_roughness(rec.material);
            let metallic = material_metallic(rec.material);
            let spec_active = metallic > 0.0 || roughness < 1.0;
            let albedo = materials[rec.material * 4u].xyz;
            let v_dir = -ray.d;
            var alpha_eff = 1.0;
            if (spec_active) {
                alpha_eff = ggx_alpha_eff(
                    roughness,
                    shade_normal_variance(px, n),
                    voxel_output_px(gid.xy, rec.t),
                );
            }
            // Accumulate list-light direct irradiance and NDF-filtered GGX specular in one loop
            // so each light casts at most one shadow ray (ADR-0044, ADR-0128).
            for (var i = 0u; i < lights.count; i++) {
                let li = lights.l[i];
                let lit = light_lit(li, rec.p, n, ns);
                if (lit > 0.0) {
                    var c = li.color;
                    if (shadow_under_liquid && (li.flags & LIGHT_SHADOWS) != 0u && walk.saw_translucent) {
                        let p_liq = rec.p + ns * 1e-3;
                        let to_l = li.pos - p_liq;
                        let d_liq = length(to_l);
                        if (d_liq > 1e-4) {
                            c *= liquid_shadow_transmit(p_liq, to_l / d_liq, d_liq);
                        }
                    }
                    let e_li = PI * lit * c;
                    e += vec4<f32>(e_li, PI * lit * color_weight(c));
                    if (spec_active) {
                        let to_l = li.pos - rec.p;
                        let d2 = dot(to_l, to_l);
                        if (d2 > 1e-8) {
                            let l_dir = to_l * inverseSqrt(d2);
                            spec += ggx_radiance(n, v_dir, l_dir, albedo, metallic, roughness, alpha_eff, e_li);
                        }
                    }
                }
            }
            let view_here = params.views[view_of(gid.xy)];
            set_ray_lift(rec, view_here);
            // The unified 3D key-light visibility sample (`sun_visibility_3d`, ADR-0122) goes to
            // the temporal pass in `vis.y` (with `KEY_COVER` in `vis.z`) when untinted; when
            // stained glass tinted the beam (`kv3.w > 0.5`, ADR-0121), its RGB key radiance joins
            // `direct_out` directly (and its tinted GGX joins `spec_out`) without changing
            // untinted hits.
            let sv = store_voxel(rec.p, ns);
            let sf = store_face(rec.axis, ns);
            let kv3 = sun_visibility_3d(rec, ns);
            if (kv3.x >= 0.0) {
                if (kv3.w > 0.5) {
                    let tk = key_light_at(rec.p, n) * kv3.xyz;
                    e += vec4<f32>(tk, luminance(tk));
                    vis = vec4<f32>(0.0, luminance(kv3.xyz), 0.0, 0.0);
                    if (spec_active) {
                        spec += ggx_radiance(n, v_dir, sky.key_dir, albedo, metallic, roughness, alpha_eff, tk);
                    }
                } else {
                    vis = vec4<f32>(0.0, kv3.x, KEY_COVER, 0.0);
                }
            }
            let far_rec = rec.level > 0u && !reads_store(rec);
            if (sky_on() && !far_rec && (params.lighting & LIGHTING_HOOK_SKY_RAYS_OFF) == 0u) {
                let use_store = reads_store(rec);
                var probe = SkyStoreProbe(0u, false, false);
                if (use_store) {
                    probe = sky_store_probe(sv, sf);
                }
                let drawn = sky_ray_drawn();
                let baked = use_store
                    && (probe.face_baked || sky_chained(probe, sf, rec.p, ns, drawn))
                    && (params.lighting & LIGHTING_HOOK_SKY_RAY_ALWAYS) == 0u;
                if (!baked) {
                    var open = 0.0;
                    if (sky_sample_read(rec, view_here)
                        || (use_store && !probe.face_baked && !probe.cell_stale && (params.history & 1u) != 0u)) {
                        open = sky_visibility_sample(rec, ns, gid.xy);
                    }
                    vis = vec4<f32>(open, vis.y, vis.z, 1.0);
                }
            }
            shading_entity = false;
            shadow_under_liquid = false;
            // A cube face's and an entity hit's emissive light are the store's (temporal.wgsl): no
            // sample, no shadow ray. Any other hit draws its own.
            if (!reads_store(rec) && !entity_reads_store(rec) && rec.level == 0u) {
                emissive = resolve_emissive(draw_candidates(gid.xy, rec.p, n), rec.p, ns);
            }
        }
    }
    // The emissive sample in rgb; the list's and the sky's (or the cutaway's hemisphere) in
    // the direct target. Stored pre-exposed: times this frame's exposure, at most HDR_MAX (ADR-0033).
    let ex = exposure_now();
    let fresh = rec.found && (entity_fresh || entity_moved(rec));
    textureStore(irradiance_out, px, vec4<f32>(min(emissive * ex, vec3<f32>(HDR_MAX)), select(0.0, 1.0, fresh)));
    textureStore(direct_out, px, min(e * ex, vec4<f32>(HDR_MAX)));
    textureStore(vis_out, px, vis);
    textureStore(spec_out, px, vec4<f32>(min(spec * ex, vec3<f32>(HDR_MAX)), 0.0));
}
