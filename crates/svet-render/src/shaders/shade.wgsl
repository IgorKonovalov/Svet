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
//   7  uniform           sky_e           `E_sky` per direction, for directional sky reflection
//                                        and `Rich` glossy reflection hit shading (ADR-0128)
//
@group(2) @binding(0) var hit_pos_in: texture_2d<f32>;

@group(2) @binding(1) var hit_info_in: texture_2d<u32>;

@group(2) @binding(2) var irradiance_out: texture_storage_2d<rgba16float, write>;

@group(2) @binding(3) var direct_out: texture_storage_2d<rgba16float, write>;

@group(2) @binding(4) var<storage, read> light_store: array<u32>;

@group(2) @binding(5) var vis_out: texture_storage_2d<rgba8unorm, write>;

@group(2) @binding(6) var spec_out: texture_storage_2d<rgba16float, write>;

@group(2) @binding(7) var<uniform> sky_e: array<vec4<f32>, 6>;

// Enables `Profile::Rich`'s single short deterministic glossy reflection ray (`P_LIGHT_RICH*`,
// ADR-0128): false on `Portable`, `Floor`, `Performance` and `High` so non-Rich light
// pipelines fold out the reflection march at pipeline creation.
override GLOSSY_REFLECT: bool = false;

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

// Compact single-locate `light_store` reader for directional environment reflection and
// `Rich` glossy hit shading (ADR-0128, ADR-0108, ADR-0131): resolves `(word, cell_rec,
// summary_rec)` once per voxel so directional face queries never repeat chunk/brick walks.
struct StoreLoc {
    word: u32,
    block: u32,
    cell: u32,
    summary: u32,
};

struct ShadeStoreFace {
    emissive: vec3<f32>,
    sky_vis: f32,
    sky_tint: vec3<f32>,
    has_sky: bool,
    valid: bool,
};

fn shade_store_locate(v: vec3<i32>) -> StoreLoc {
    let shift = u32(params.store_origin.w);
    let per = 3u - shift;
    let c = vec3<i32>(v.x >> shift, v.y >> shift, v.z >> shift);
    let b = vec3<i32>(c.x >> per, c.y >> per, c.z >> per);
    let w = vec3<i32>(b.x >> 3u, b.y >> 3u, b.z >> 3u) - params.store_origin.xyz;
    let size = params.store_size.xyz;
    if (any(w < vec3<i32>(0)) || any(w >= size)) {
        return StoreLoc(0u, 0u, 0u, 0u);
    }
    let word = light_store[STORE_TABLE + u32(w.x + size.x * (w.y + size.y * w.z))];
    let block = word & TABLE_FIRST;
    if (block == 0u) {
        return StoreLoc(0u, 0u, 0u, 0u);
    }
    let s = b & vec3<i32>(7);
    let dir = light_store[block + u32(s.x + 8 * (s.y + 8 * s.z))];
    var cell = 0u;
    if (dir != 0u) {
        let n = 1 << per;
        let l = c & vec3<i32>(n - 1);
        let sub = u32(l.x + n * (l.y + n * l.z));
        let cells = u32(n * n * n);
        cell = block + (dir >> 11u) - BRICK_WORDS * cells + BRICK_WORDS * sub;
    }
    return StoreLoc(word, block, cell, block + STORE_SUMMARY_AT);
}

// Cardinal axis + normal for `bake::Store` lookups when `axis < 0` (entity hits or rays
// starting inside rock, matching `temporal.wgsl`): snaps to the normal's dominant cardinal
// axis so `store_face` always stays in `0u..6u`.
struct StoreAxis {
    axis: i32,
    nf: vec3<f32>,
};

fn store_cardinal(axis: i32, n: vec3<f32>, fallback_nf: vec3<f32>) -> StoreAxis {
    if (axis >= 0) {
        return StoreAxis(axis, fallback_nf);
    }
    let an = abs(n);
    let ax = select(select(2, 1, an.y >= an.z), 0, an.x >= an.y && an.x >= an.z);
    let nf = select(
        vec3<f32>(0.0),
        vec3<f32>(select(-1.0, 1.0, n[ax] >= 0.0)),
        axis_mask(ax),
    );
    return StoreAxis(ax, nf);
}

fn shade_store_face(
    loc: StoreLoc,
    face: u32,
    want_sky: bool,
    allow_summary_sky: bool,
) -> ShadeStoreFace {
    if (face >= 6u || loc.block == 0u) {
        return ShadeStoreFace(vec3<f32>(0.0), 0.0, vec3<f32>(1.0), false, false);
    }
    var rec = 0u;
    var from_summary = false;
    if (loc.cell != 0u && ((light_store[loc.cell + 6u] >> (16u + face)) & 1u) != 0u) {
        rec = loc.cell;
    } else if (((light_store[loc.summary + 6u] >> (16u + face)) & 1u) != 0u) {
        rec = loc.summary;
        from_summary = true;
    }
    if (rec == 0u) {
        return ShadeStoreFace(vec3<f32>(0.0), 0.0, vec3<f32>(1.0), false, false);
    }
    let tail = light_store[rec + 6u];
    var em = t9e5_unpack(light_store[rec + face]);
    let vis_w = light_store[rec + VIS_WORD + 1u];
    // Roofed enclosed interior hits (`!allow_summary_sky`, Plan 0224 Phase 1) suppress
    // `loc.summary` sky fallback so exterior roof summaries never band enclosed gallery walls.
    let has_sky = want_sky
        && (!from_summary || allow_summary_sky)
        && (vis_w & VIS_BAKED) != 0u
        && (vis_w & SKY_STALE) == 0u;
    var sb = 0.0;
    var sky_tint = vec3<f32>(1.0);
    if (has_sky) {
        sb = f32((light_store[rec + VIS_WORD + face / 4u] >> (8u * (face % 4u))) & 255u) / 255.0;
        let hi = light_store[rec + TINT_WORD + 1u];
        if ((hi & SKY_TINT_BAKED) != 0u) {
            let tw = select(light_store[rec + TINT_WORD], hi, face >= 3u);
            let p = (tw >> (10u * (face % 3u))) & 0x3FFu;
            sky_tint = vec3<f32>(
                f32(p & 7u) / 7.0,
                f32((p >> 3u) & 15u) / 15.0,
                f32((p >> 7u) & 7u) / 7.0,
            );
        }
    }
    if ((loc.word & TABLE_FADING) != 0u) {
        let shape = light_store[loc.block + STORE_FADE_SHAPE];
        let t = store_fade_weight(light_store[loc.block + STORE_FADE_AT], shape);
        if (t < 1.0) {
            let old = light_store[loc.block + STORE_FADE_FROM];
            let prev = select(loc.block + STORE_FADE_CHAIN, rec - loc.block + old, old != 0u);
            let has_prev = old != 0u || ((light_store[prev + 6u] >> (16u + face)) & 1u) != 0u;
            let was = select(vec3<f32>(0.0), t9e5_unpack(light_store[prev + face]), has_prev);
            em = mix(was, em, t);
            if (has_sky && (shape & STORE_FADE_VIS) != 0u) {
                let pv = light_store[prev + VIS_WORD + 1u];
                if ((pv & VIS_BAKED) != 0u && (pv & SKY_STALE) == 0u) {
                    let psb = f32((light_store[prev + VIS_WORD + face / 4u] >> (8u * (face % 4u))) & 255u) / 255.0;
                    sb = mix(psb, sb, t);
                }
            }
        }
    }
    return ShadeStoreFace(em * emission_scale[tail & 0xFFFFu], sb * sb, sky_tint, has_sky, true);
}

// Directional `bake::Store` and open-sky environment reflection radiance arriving along
// `r_dir = reflect(ray.d, n)` at hit `rec` (`0` extra rays, ADR-0128).
fn shade_env_radiance(
    rec: HitRecord,
    sv: vec3<i32>,
    sf: u32,
    n: vec3<f32>,
    ns: vec3<f32>,
    r_dir: vec3<f32>,
    roughness: f32,
) -> vec3<f32> {
    let has_sky = sky_on();
    let q_env = rec.p + ns * (f32(COLUMN_CELL) + 0.5);
    let open_col = has_sky && above_column(q_env);
    let loc = shade_store_locate(sv);
    let own = shade_store_face(loc, sf, has_sky, open_col);
    var em_sum = vec3<f32>(0.0);
    var em_w = 0.0;
    var sky_sum = 0.0;
    var tint_sum = vec3<f32>(0.0);
    var sky_w = 0.0;
    for (var a = 0u; a < 3u; a++) {
        let wa = r_dir[a] * r_dir[a];
        if (wa < 1e-4) {
            continue;
        }
        let f = 2u * a + select(0u, 1u, r_dir[a] > 0.0);
        var tap = own;
        if (f != sf) {
            tap = shade_store_face(loc, f, has_sky, open_col);
        }
        if (tap.valid) {
            em_sum += tap.emissive * wa;
            em_w += wa;
            if (tap.has_sky) {
                sky_sum += tap.sky_vis * wa;
                tint_sum += (tap.sky_vis * tap.sky_tint) * wa;
                sky_w += wa;
            }
        }
    }
    var e_store = own.emissive;
    if (em_w > 0.0) {
        let dir_em = em_sum / em_w;
        e_store = select(dir_em, mix(own.emissive, dir_em, clamp(em_w, 0.0, 1.0)), own.valid);
    }
    var env_rad = e_store * (1.0 / PI);
    if (has_sky) {
        var sky_vis = 0.0;
        var sky_tint = vec3<f32>(1.0);
        if (sky_w > 0.0) {
            sky_vis = sky_sum / sky_w;
            if (sky_sum > 1e-5) {
                sky_tint = tint_sum / sky_sum;
            }
        } else if (own.has_sky) {
            sky_vis = own.sky_vis;
            sky_tint = own.sky_tint;
        } else {
            let open = n.z > -0.5 && open_col;
            sky_vis = select(0.0, clamp(0.5 * (1.0 + n.z), 0.0, 1.0), open);
        }
        if (sky_vis > 0.0) {
            let l_hemi = sky_open_by_normal_in(sky_e, n) * (1.0 / PI);
            let r_sky = sky_radiance(vec3<f32>(r_dir.x, r_dir.y, max(r_dir.z, 0.0)));
            let up_w = smoothstep(-0.25, 0.15, r_dir.z);
            let l_dir = mix(l_hemi * 0.45, r_sky, up_w);
            let l_sky_env = mix(l_dir, l_hemi, roughness * roughness);
            env_rad += (sky_vis * sky_tint) * l_sky_env;
            if ((sky.flags & SKY_KEY) != 0u && sky.key_dir.z > 0.02 && sky_vis < 0.38) {
                let interior_w = 1.0 - smoothstep(0.16, 0.38, sky_vis);
                let sun_elev = smoothstep(0.02, 0.18, sky.key_dir.z);
                let sun_i = sky.key_e * transmittance(sky_altitude(rec.p), sky.key_dir.z);
                let dir_w = 0.45 + 0.55 * max(dot(r_dir, -sky.key_dir), 0.0);
                env_rad += (sky_vis * sky_tint) * interior_w * sun_elev * (0.065 * dir_w / PI) * sun_i;
            }
        }
    }
    return env_rad;
}

// Maximum reach of `Profile::Rich` deterministic glossy reflection rays in metres (`160`
// voxels at `0.10 m`).
const GLOSSY_REACH_M: f32 = 16.0;

// Direct single-voxel material lookup for a `Rich` glossy reflection hit directly from the
// `walk` state left by `trace_walk` (handles both level-0 and `LOD_BIT` mip-brick hits
// without repeating chunk-table reads or inlining `descend`, Plan 0173 Phase 5).
fn shade_voxel_material(v: vec3<i32>) -> u32 {
    let be = walk.brick_entry;
    if (be == 0u) {
        return 0u;
    }
    if ((be & FULL_BIT) == 0u) {
        return be & MATERIAL_MASK;
    }
    let l = vec3<u32>((v >> vec3<u32>(walk.level)) & vec3<i32>(7));
    return voxel_material(be, l.x + 8u * (l.y + 8u * l.z));
}

// Fast column-gated key sun/moon visibility at a reflected hit `(p_r, n_r)` (`liquid.wgsl::
// liquid_key_vis_coarse` pattern, 0 extra 3D shadow marches, Plan 0173 Phase 2).
fn glossy_key_vis_coarse(p_r: vec3<f32>, n_r: vec3<f32>) -> f32 {
    let l = sky.key_dir;
    if ((sky.flags & SKY_KEY) == 0u || l.z <= 0.0 || dot(n_r, l) <= 0.0) {
        return 0.0;
    }
    let q0 = p_r + n_r * (f32(COLUMN_CELL) + 0.5);
    if (!above_column(q0)) {
        return 0.0;
    }
    let dists = array<f32, 2>(32.0, 128.0);
    for (var i = 0; i < 2; i++) {
        let q = q0 + l * dists[i];
        let top = column_top_if_loaded(q);
        if (top != COLUMN_NONE_I && f32(top) + 1.0 > q.z) {
            return 0.0;
        }
    }
    return 1.0;
}

// Shades a `Profile::Rich` reflected hit at `(p_r, n_r, axis_r, mat_r)` from `light_store`,
// `sky_e`, `glossy_key_vis_coarse`, and `emission_of(mat_r)` (ADR-0128).
fn shade_glossy_hit(p_r: vec3<f32>, n_r: vec3<f32>, axis_r: i32, mat_r: u32) -> vec3<f32> {
    let alb = materials[mat_r * 4u].xyz;
    let em = emission_of(mat_r);
    let met = material_metallic(mat_r);
    var e_tot = vec3<f32>(0.0);
    let has_sky = sky_on();
    var sky_vis = 0.0;
    var sky_tint = vec3<f32>(1.0);
    var got_sky = false;
    let sa_r = store_cardinal(axis_r, n_r, n_r);
    let v_r = store_voxel(p_r, sa_r.nf);
    let f_r = store_face(sa_r.axis, sa_r.nf);
    let q_r = p_r + n_r * (f32(COLUMN_CELL) + 0.5);
    let open_r = has_sky && above_column(q_r);
    let st = shade_store_face(shade_store_locate(v_r), f_r, has_sky, open_r);
    if (st.valid) {
        e_tot += st.emissive;
        sky_vis = st.sky_vis;
        sky_tint = st.sky_tint;
        got_sky = st.has_sky;
    }
    if (has_sky) {
        if (!got_sky) {
            let open = n_r.z > -0.5 && open_r;
            sky_vis = select(0.0, select(0.5, 1.0, n_r.z > 0.5), open);
        }
        e_tot += sky_vis * sky_tint * sky_open_by_normal_in(sky_e, n_r);
        let kv = glossy_key_vis_coarse(p_r, n_r);
        if (kv > 0.0) {
            e_tot += key_light_at(p_r, n_r) * kv;
        } else if ((sky.flags & SKY_KEY) != 0u && sky.key_dir.z > 0.02 && sky_vis > 0.0 && sky_vis < 0.38) {
            let interior_w = 1.0 - smoothstep(0.16, 0.38, sky_vis);
            let sun_elev = smoothstep(0.02, 0.18, sky.key_dir.z);
            let sun_i = sky.key_e * transmittance(sky_altitude(p_r), sky.key_dir.z);
            let dir_w = 0.45 + 0.55 * max(dot(n_r, -sky.key_dir), 0.0);
            e_tot += (sky_vis * sky_tint) * interior_w * sun_elev * (0.065 * dir_w) * sun_i;
        }
    }
    return alb * (1.0 - 0.5 * met) * (e_tot * (1.0 / PI)) + em;
}

// Traces one deterministic, unjittered short glossy reflection ray under `Profile::Rich`
// (`roughness <= 0.35`, effective Schlick `F_view` above threshold, `dot(R, ns) > 0`),
// blending smoothly to `env_rad` across the distance cap, roughness `0.25..0.35`, and Fresnel
// gate `0.08..0.14` (ADR-0128, Plan 0173 Phase 2).
fn trace_glossy_reflection(
    rec: HitRecord,
    ns: vec3<f32>,
    r_dir: vec3<f32>,
    roughness: f32,
    f_peak: f32,
    env_rad: vec3<f32>,
) -> vec3<f32> {
    if (roughness > 0.35 || f_peak <= 0.08 || dot(r_dir, ns) <= 0.0) {
        return env_rad;
    }
    let w_rough = 1.0 - smoothstep(0.25, 0.35, roughness);
    let w_fres = smoothstep(0.08, 0.14, f_peak);
    let w_trace = w_rough * w_fres;
    if (w_trace <= 0.0) {
        return env_rad;
    }
    let vox_m = max(select(0.10, params.voxel_size, params.voxel_size > 0.0), 1e-4);
    let reach = GLOSSY_REACH_M / vox_m;
    let r_o = shadow_origin(rec.p, ns);
    sky_rule = false;
    shadow_styles = false;
    skip_origin_cell = false;
    brick_coarse_t = BIG;
    let wh = trace_walk(r_o, r_dir, reach, false);
    let t_cap = select(reach, wh.t, wh.found);
    var eh = EntityHit(false, t_cap, 0u, vec3<f32>(0.0), 0u);
    if (ENTITIES) {
        entity_first_hit = false;
        entity_skip_origin_solid = rec.entity;
        eh = entity_march(r_o, r_dir, t_cap);
        entity_skip_origin_solid = false;
    }
    var traced = env_rad;
    if (eh.found) {
        let p_r = r_o + r_dir * eh.t;
        let hit_rad = shade_glossy_hit(p_r, eh.n, -1, eh.material);
        let dist_w = 1.0 - smoothstep(0.75 * reach, reach, eh.t);
        traced = mix(env_rad, hit_rad, dist_w);
    } else if (wh.found) {
        let p_r = r_o + r_dir * wh.t;
        var n_r = -r_dir;
        if (wh.axis >= 0) {
            n_r = select(vec3<f32>(0.0), vec3<f32>(select(1.0, -1.0, r_dir[wh.axis] > 0.0)), axis_mask(wh.axis));
        }
        let mat_r = shade_voxel_material(wh.voxel);
        let hit_rad = shade_glossy_hit(p_r, n_r, wh.axis, mat_r);
        let dist_w = 1.0 - smoothstep(0.75 * reach, reach, wh.t);
        traced = mix(env_rad, hit_rad, dist_w);
    } else if (sky_on() && r_dir.z > 0.0 && above_column(march_end)) {
        traced = sky_radiance(r_dir);
    }
    return mix(env_rad, traced, w_trace);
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
// and not SKY_STALE (no dig job is queued for the chunk), or the no-record prior holds its value
// where the summary is not SKY_STALE and the hit `p` lifted SEED_LIFT along the face normal `nf`
// is not under its own column's top (ADR-0118; a covered face takes the sky rays) or the pass
// draws no sky ray at the face (`drawn` false, walk.wgsl's `sky_ray_drawn`).
fn sky_chained(probe: SkyStoreProbe, face: u32, p: vec3<f32>, nf: vec3<f32>, drawn: bool) -> bool {
    let mode = (light_store[STORE_FLAGS] >> 2u) & 3u;
    if (mode == 0u || mode == 2u || probe.cell_stale) {
        return false;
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
    if (far.levels > 5u) {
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
    var under_liquid_sky_tr = vec3<f32>(0.0);
    var has_water_sky_tr = false;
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
            let sa = store_cardinal(rec.axis, n, ns);
            let sv = select(
                store_voxel(rec.p, sa.nf),
                subvoxel_host_voxel(rec.p),
                rec.subvoxel != 0u,
            );
            let p_store = select(
                rec.p,
                vec3<f32>(rec.p.x, rec.p.y, f32(sv.z + 1)),
                rec.subvoxel != 0u,
            );
            let sf = store_face(sa.axis, sa.nf);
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
            if (sky_on() && !far_rec && !light_hook(LIGHTING_HOOK_SKY_RAYS_OFF)) {
                let use_store = reads_store(rec);
                var probe = SkyStoreProbe(0u, false, false);
                if (use_store) {
                    probe = sky_store_probe(sv, sf);
                }
                let drawn = sky_ray_drawn();
                let baked = use_store
                    && (probe.face_baked || sky_chained(probe, sf, p_store, ns, drawn))
                    && !light_hook(LIGHTING_HOOK_SKY_RAY_ALWAYS);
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
            // Downward RGB Beer-Lambert diffuse sky transmittance and distant-valley horizon
            // occlusion (> 51 m, beyond `bake.wgsl`'s sky-ray cap) through the water column above
            // a near underwater cube face, carried in unused `irradiance_out.rgb` to `temporal.wgsl`
            // and applied to underwater environment reflections so near lakebeds match far-field
            // water seamlessly inside steep alpine valleys (Plan 0166).
            if (rec.under_liquid && (params.lighting2 & LIGHTING2_LIQUID) != 0u
                && reads_store(rec) && sky_on()) {
                let t_vert = liquid_shadow_transmit(
                    rec.p + ns * 1e-3,
                    vec3<f32>(0.0, 0.0, 1.0),
                    1000.0,
                );
                let tv = max(t_vert, vec3<f32>(1e-6));
                var sky_tr = select(
                    vec3<f32>(0.0),
                    pow(tv, vec3<f32>(1.0 / 0.7)),
                    t_vert > vec3<f32>(1e-6),
                );
                if (far.levels > 0u) {
                    let octants = array<vec2<f32>, 8>(
                        vec2<f32>(1.0, 0.0),
                        vec2<f32>(0.70710677, 0.70710677),
                        vec2<f32>(0.0, 1.0),
                        vec2<f32>(-0.70710677, 0.70710677),
                        vec2<f32>(-1.0, 0.0),
                        vec2<f32>(-0.70710677, -0.70710677),
                        vec2<f32>(0.0, -1.0),
                        vec2<f32>(0.70710677, -0.70710677),
                    );
                    let rings = array<f32, 3>(512.0, 1600.0, 5200.0);
                    let ring_mips = array<u32, 3>(1u, 2u, 3u);
                    var h_sum = 0.0;
                    for (var k = 0u; k < 8u; k++) {
                        let u = octants[k];
                        var tan_h = 0.0;
                        for (var r = 0u; r < 3u; r++) {
                            let d_r = rings[r];
                            let top = column_top_if_loaded_mip(rec.p.xy + u * d_r, ring_mips[r]);
                            if (top != COLUMN_NONE_I) {
                                tan_h = max(tan_h, (f32(top) + 1.0 - rec.p.z) / d_r);
                            }
                        }
                        h_sum += 1.0 / (1.0 + tan_h * tan_h);
                    }
                    sky_tr *= clamp(h_sum * 0.125, 0.0, 1.0);
                }
                under_liquid_sky_tr = sky_tr;
                has_water_sky_tr = true;
            }
            // A cube face's and an entity hit's emissive light are the store's (temporal.wgsl): no
            // sample, no shadow ray. Any other hit draws its own.
            if (!reads_store(rec) && !entity_reads_store(rec) && rec.level == 0u) {
                emissive = resolve_emissive(draw_candidates(gid.xy, rec.p, n), rec.p, ns);
            }
            // Directional `bake::Store` / sky environment reflection and `Profile::Rich` short
            // deterministic glossy reflection march (ADR-0128, Plan 0173 Phase 2).
            if (spec_active) {
                let ndv = max(dot(n, v_dir), 1e-4);
                let f_view = ggx_fresnel_view(albedo, metallic, roughness, ndv);
                let r_dir = reflect(ray.d, n);
                let env_rad = shade_env_radiance(rec, sv, sf, n, ns, r_dir, roughness);
                var refl_rad = env_rad;
                if (GLOSSY_REFLECT && rec.level == 0u) {
                    let f_peak = max(f_view.x, max(f_view.y, f_view.z));
                    refl_rad = trace_glossy_reflection(rec, ns, r_dir, roughness, f_peak, env_rad);
                }
                if (has_water_sky_tr) {
                    refl_rad *= under_liquid_sky_tr;
                }
                spec += f_view * refl_rad;
            }
        }
    }
    // The emissive sample in rgb; the list's and the sky's (or the cutaway's hemisphere) in
    // the direct target. Stored pre-exposed: times this frame's exposure, at most HDR_MAX (ADR-0033).
    let ex = exposure_now();
    let fresh = rec.found && (entity_fresh || entity_moved(rec));
    let irr_rgb = select(
        min(emissive * ex, vec3<f32>(HDR_MAX)),
        under_liquid_sky_tr,
        has_water_sky_tr,
    );
    textureStore(irradiance_out, px, vec4<f32>(irr_rgb, select(0.0, 1.0, fresh)));
    textureStore(direct_out, px, min(e * ex, vec4<f32>(HDR_MAX)));
    textureStore(vis_out, px, vis);
    textureStore(spec_out, px, vec4<f32>(clamp(spec * ex, vec3<f32>(0.0), vec3<f32>(HDR_MAX)), 0.0));
}
