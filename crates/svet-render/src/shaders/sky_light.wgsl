// The sky's light at a hit (ADR-0027): the key light's directional sample, one shadow ray
// toward a point of its disc, and the sky rays' visibility, cosine-weighted about the shading
// normal (ADR-0070).
// Compiled into the light pass alone, after light.wgsl (the shadow walk and the sky ray the
// bake draws too), sky_atmosphere.wgsl and sky.wgsl; never into the bake, nor the probe or
// gradient passes.
//
// An absent chunk is air to the key light's ray: one that leaves the resident world or the
// window has reached the sun. A sky ray that ends without a hit (its cap, an absent chunk, the
// window's face) reached the sky iff it ended above its column's top (`sky_ray_open`).

// The random-number dimensions of the key light's disc sample, above the candidates'.
const KEY_DIM: u32 = 1000u;

// A key light's shadow ray runs until it leaves the window (or MAX_STEPS).
const KEY_RAY_LEN: f32 = 1.0e6;

// Distance in voxels along a level-0 3D sun shadow ray beyond which non-translucent,
// non-absorbing Full bricks escalate to 8^3 coarse brick occupancy (ADR-0122, Plan 0156).
const SUN_3D_ESCALATE_T: f32 = 32.0;

// Uniform clip-chunk table-entry flag (mirrors far_field.wgsl's CLIP_UNIFORM_BIT).
const SUN_CLIP_UNIFORM_BIT: u32 = 0x80000000u;

// Walk one resident clip level `k` (`1..=3`) along `o + d * t` from world distance `t_in`.
// Returns -1.0 on an opaque hit, else the world distance `t` where the ray leaves level `k`'s
// resident chunks (an ABSENT entry or the level window's boundary) so the caller escalates to
// `k + 1`. Scalar shifts throughout keep NVIDIA Vulkan codegen safe.
fn sun_walk_clip_level(
    o: vec3<f32>,
    d: vec3<f32>,
    inv: vec3<f32>,
    t_in: f32,
    k: u32,
) -> f32 {
    let w = far.window;
    if (w <= 0) {
        return t_in;
    }
    let cell_vox = f32(1u << k);
    let inv_cell = 1.0 / cell_vox;
    let ok = o * inv_cell;
    var tk = t_in * inv_cell;

    let lo_c = clip_min(k);
    let bmin_i = lo_c * 64;
    let bmax_i = (lo_c + vec3<i32>(w)) * 64;
    let level_base = far.table_base + (k - 1u) * u32(w * w * w);

    var v = voxel_at(ok + d * tk, d);
    if (any(v < bmin_i) || any(v >= bmax_i)) {
        return t_in;
    }

    var in_chunk = false;
    var cur_chunk = vec3<i32>(0);
    var cur_entry = ABSENT;
    var cur_base = 0u;
    var bits_word = ABSENT;
    var bits = vec2<u32>(0u);
    var in_brick = false;
    var cur_brick = vec3<i32>(0);
    var brick_entry = 0u;
    var brick_shard = 0u;
    var brick_base = 0u;
    var mask_word = ABSENT;
    var mask = vec4<u32>(0u);

    let max_steps = u32(w) * 16u + 64u;
    for (var step = 0u; step < max_steps; step++) {
        if (any(v < bmin_i) || any(v >= bmax_i)) {
            return tk * cell_vox;
        }
        let chunk = vec3<i32>(v.x >> 6u, v.y >> 6u, v.z >> 6u);
        if (!in_chunk || any(chunk != cur_chunk)) {
            in_chunk = true;
            cur_chunk = chunk;
            in_brick = false;
            bits_word = ABSENT;
            let wr = ((chunk % w) + w) % w;
            cur_entry = chunk_table[level_base + u32(wr.x + w * (wr.y + w * wr.z))];
            cur_base = (cur_entry & RECORD_MASK) * RECORD_WORDS;
        }
        if (cur_entry == ABSENT) {
            return tk * cell_vox;
        }
        var size = 0;
        if ((cur_entry & SUN_CLIP_UNIFORM_BIT) != 0u) {
            if ((cur_entry & EMPTY_BIT) != 0u) {
                size = 64;
            } else {
                return -1.0;
            }
        } else if ((cur_entry & EMPTY_BIT) != 0u) {
            size = 64;
        } else {
            let lc = v - chunk * 64;
            let b = vec3<i32>(lc.x >> 3u, lc.y >> 3u, lc.z >> 3u);
            let gx = u32(b.x >> 1u);
            let gy = u32(b.y >> 1u);
            let gz = u32(b.z >> 1u);
            let bw = cur_base + 4u * gz + (gy >> 1u);
            if (bw != bits_word) {
                bits_word = bw;
                bits = vec2<u32>(chunk_records[bw], chunk_records[bw + 2u]);
            }
            let bm = 0x0303u << (2u * gx + 16u * (gy & 1u));
            if (((bits.x | bits.y) & bm) == 0u) {
                size = 16;
            } else {
                if (!in_brick || any(b != cur_brick)) {
                    in_brick = true;
                    cur_brick = b;
                    brick_entry = chunk_records[cur_base + ENTRY_WORD + u32(b.x + 8 * (b.y + 8 * b.z))];
                    if ((brick_entry & FULL_BIT) != 0u) {
                        let slot = shard_index(brick_entry & UNIT_MASK, 0u, params.units_per_shard);
                        brick_shard = slot.x;
                        brick_base = slot.y;
                    }
                }
                if (brick_entry == 0u) {
                    size = 8;
                } else if ((brick_entry & FULL_BIT) == 0u) {
                    return -1.0;
                } else {
                    let l = vec3<u32>(lc - b * 8);
                    let idx = l.x + 8u * (l.y + 8u * l.z);
                    let qx = l.x >> 2u;
                    let qy = l.y >> 2u;
                    let qz = l.z >> 2u;
                    let w_off = 8u * qz + qy;
                    let w4 = (brick_entry & UNIT_MASK) * UNIT_WORDS + w_off;
                    if (w4 != mask_word) {
                        mask_word = w4;
                        mask = brick_mask4(brick_shard, brick_base + w_off);
                    }
                    if (((mask.x | mask.y | mask.z | mask.w) & (0x0F0F0F0Fu << (4u * qx))) == 0u) {
                        size = 4;
                    } else {
                        let hx = l.x >> 1u;
                        let hy = l.y >> 1u;
                        let j = 2u * ((l.z >> 1u) & 1u);
                        if (((mask[j] | mask[j + 1u]) & (0x0303u << (2u * hx + 16u * (hy & 1u)))) == 0u) {
                            size = 2;
                        } else if ((mask[l.z & 3u] & (1u << (idx & 31u))) == 0u) {
                            size = 1;
                        } else {
                            return -1.0;
                        }
                    }
                }
            }
        }
        let ex = exit_cell(ok, d, inv, v, size);
        tk = ex.t;
        v = ex.v;
    }
    return tk * cell_vox;
}

// Stateless 1-ray center-of-disc 3D hierarchical sun visibility across level 0 (fine -> coarse
// 8^3 bricks past SUN_3D_ESCALATE_T, honouring `walk.saw_translucent` and STYLE_ABSORB) and
// resident 1-bit clip levels 1..=3 (ADR-0122, Plan 0156). Returns -1.0 where no key light falls
// on the face, 0.0 in shadow, or transmittance in (0, 1] when lit.
fn sun_visibility_3d(rec: HitRecord, ns: vec3<f32>) -> f32 {
    if (all(key_light_at(rec.p, rec.n) <= vec3<f32>(0.0))
        || (params.lighting & LIGHTING_HOOK_KEY_OFF) != 0u) {
        return -1.0;
    }
    if (rec.level > 0u && (params.lighting2 & LIGHTING2_HOOK_FAR_LIT) != 0u) {
        return 1.0;
    }
    let d = sky.key_dir;
    let inv = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
    let face_lit = dot(ns, d) > 0.0;
    let bias_dir = select(rec.n, ns, face_lit);
    var trans = 1.0;
    var t_world = 0.0;
    var start_level = rec.level;

    if (rec.level == 0u) {
        var o0 = sky_origin(rec.p, ns);
        if (!face_lit && !rec.entity && rec.axis >= 0) {
            o0 = shadow_origin(rec.p, ns) + rec.n * LIFT;
        }
        skip_origin_cell = any(ray_lift != vec3<f32>(0.0)) || !face_lit;
        absorb_on = (params.lighting & LIGHTING_SHADOW_STYLES) != 0u;
        absorb_tau = 0.0;
        sky_rule = true;
        brick_coarse_t = SUN_3D_ESCALATE_T;
        let hit0 = shadowed_styled(o0, d, KEY_RAY_LEN);
        brick_coarse_t = BIG;
        sky_rule = false;
        absorb_on = false;
        skip_origin_cell = false;
        if (hit0) {
            return 0.0;
        }
        if (ENTITY_SHADOWS && (params.lighting2 & LIGHTING2_ENTITY_SUN) != 0u) {
            entity_first_hit = true;
            let e_hit = entity_march(o0, d, KEY_RAY_LEN).found;
            entity_first_hit = false;
            if (e_hit) {
                return 0.0;
            }
        }
        trans = exp(-absorb_tau);
        t_world = max(dot(march_end - o0, d), 0.0);
        start_level = 1u;
    }

    for (var k = start_level; k <= far.levels; k++) {
        if (k == 0u) {
            continue;
        }
        let cell_vox = f32(1u << k);
        let bias = select(1.5 * cell_vox, max(1.0, cell_vox), face_lit);
        let o_k = rec.p + bias_dir * bias;
        let next_t = sun_walk_clip_level(o_k, d, inv, t_world, k);
        if (next_t < 0.0) {
            return 0.0;
        }
        t_world = next_t;
    }
    return trans;
}

// The key light's ray's origin offset at the light pass's pixel beyond its shadow origin:
// light.wgsl's `LIFT` voxels along the shading normal times the far normal's blend weight where
// that is over one half, else 0 (`set_ray_lift`). A nonzero lift also sets the walk's
// `skip_origin_cell`. The sky rays take `sky_ray_frame` instead.
var<private> ray_lift: vec3<f32> = vec3<f32>(0.0);

// Sets `ray_lift` for a world cube-face hit `rec` seen by view `v` in the face normal mode: its
// shading normal times LIFT and the far normal's weight, where the weight is over one half.
fn set_ray_lift(rec: HitRecord, v: View) {
    ray_lift = vec3<f32>(0.0);
    if (rec.entity || rec.axis < 0 || normal_mode() != NORMAL_FACE
        || (params.lighting & LIGHTING_HOOK_NO_STAIR) != 0u) {
        return;
    }
    let w = far_normal_weight(v, rec.t);
    if (w > 0.5) {
        ray_lift = rec.n * (LIFT * w);
    }
}

// Where the key and sky rays of a hit at `p` with shadow normal `ns` start: its shadow origin,
// lifted by `ray_lift`.
fn sky_origin(p: vec3<f32>, ns: vec3<f32>) -> vec3<f32> {
    return shadow_origin(p, ns) + ray_lift;
}

// Whether a lighting ray from `o` along `d` finds rock (or, with ENTITY_SHADOWS, an entity)
// before the sky. A lifted ray (`ray_lift`) steps out of a solid voxel it starts in. Leaves in
// `absorb_tau` the optical depth through SHADOW_ABSORB materials the ray passed (walk.wgsl's
// `absorb_on`), 0 with no style set.
fn sky_shadowed(o: vec3<f32>, d: vec3<f32>, len: f32) -> bool {
    skip_origin_cell = any(ray_lift != vec3<f32>(0.0));
    absorb_on = (params.lighting & LIGHTING_SHADOW_STYLES) != 0u;
    absorb_tau = 0.0;
    let s = shadowed_styled(o, d, len);
    absorb_on = false;
    skip_origin_cell = false;
    return s || (ENTITY_SHADOWS && entity_march(o, d, len).found);
}

// The key light's sample at a hit at `p`, normal `n`, shadow normal `ns`, lighting pixel `px`:
// The key light's visibility at a hit, the share of `key_light_at(p, n)` that arrives: 1 where
// one shadow ray toward a uniform point of its disc reaches the sky, times its transmittance
// through SHADOW_ABSORB materials, else 0; -1 where no key light falls on the face (none set, it
// faces away, or LIGHTING_HOOK_KEY_OFF). Under `approach` (`key_approach_at`) the ray runs toward
// the disc's centre and the visibility is its closest-approach visibility (walk.wgsl's
// `approach_on`) times its transmittance; under LIGHTING_HOOK_KEY_NO_JITTER (a reading hook) the
// one ray runs toward the disc's centre. Elsewhere the temporal pass keeps its running mean in
// the visibility pair's g and lights the face by `key_light_at` times that mean (ADR-0070's pair,
// ADR-0027's ray). A clip level's hit casts none (`term_key_visibility`).
fn key_visibility(p: vec3<f32>, n: vec3<f32>, ns: vec3<f32>, px: vec2<u32>, approach: bool) -> f32 {
    let k = key_light_at(p, n);
    if (all(k <= vec3<f32>(0.0)) || (params.lighting & LIGHTING_HOOK_KEY_OFF) != 0u) {
        return -1.0;
    }
    if (approach) {
        approach_on = true;
        approach_tan = max(tan(sky.key_radius), 1.0e-4);
        approach_min = 1.0;
        let hit = sky_shadowed(sky_origin(p, ns), sky.key_dir, KEY_RAY_LEN);
        approach_on = false;
        return select(clamp(approach_min, 0.0, 1.0) * exp(-absorb_tau), 0.0, hit);
    }
    var d = disc_direction(sky.key_dir, sky.key_radius, rand(px, KEY_DIM), rand(px, KEY_DIM + 1u));
    if ((params.lighting & LIGHTING_HOOK_KEY_NO_JITTER) != 0u) {
        d = sky.key_dir;
    }
    if (sky_shadowed(sky_origin(p, ns), d, KEY_RAY_LEN)) {
        return 0.0;
    }
    return exp(-absorb_tau);
}

// The entities' share of the key light at a world cube face whose key visibility the far
// estimate answers (ADR-0117, `Lighting::entity_sun_shadow`): one walk of the entities alone
// (`entity_march`, no world march) from `o` toward the key light's disc centre for `len`
// voxels, with no random number, ended at the first entity voxel it meets: 0 where the ray
// meets one, else 1. 1 with the row off, or in a pipeline that walks no entity.
fn entity_sun_factor(o: vec3<f32>, len: f32) -> f32 {
    if (!ENTITY_SHADOWS || (params.lighting2 & LIGHTING2_ENTITY_SUN) == 0u) {
        return 1.0;
    }
    entity_first_hit = true;
    let hit = entity_march(o, sky.key_dir, len).found;
    entity_first_hit = false;
    return select(1.0, 0.0, hit);
}

// How far off the face's centre the near cover ray starts, in voxels: inside the air voxel in
// front, so a caster a voxel from the face shades it (SHADOW_OFFSET's half voxel steps past it).
const KEY_COVER_OFFSET: f32 = 0.01;

// The near cover source (`Lighting::key_cover` `ray`, Plan 0100 Phase 6, ADR-0084) at cube-face
// hit `rec`, shadow normal `ns`, seen by view `v`: where the far normal's
// weight is under one half, the column horizon at the hit
// (`key_horizon_at`, the temporal pass's own read) and, where that reads under 1, the larger of
// it and one ray from the face's centre (the level-0 voxel's behind the hit, half a voxel along
// `ns`) toward the disc's centre, times its transmittance; under LIGHTING_PENUMBRA_APPROACH the
// ray's closest-approach score; times the clip levels' horizon (`key_levels_visibility`). No
// random number, no history: a function of the face and the frame's key direction. -1 where the
// arm is off or the face is past the near.
fn key_cover_near(rec: HitRecord, ns: vec3<f32>, v: View) -> f32 {
    if ((params.lighting2 & LIGHTING2_KEY_COVER_RAY) == 0u || rec.axis < 0 || rec.entity) {
        return -1.0;
    }
    if (far_normal_weight(v, rec.t) >= 0.5) {
        return -1.0;
    }
    let h = key_horizon_at(rec.p, ns);
    let lv = key_levels_visibility(rec.p, ns);
    if (h >= 1.0 || lv <= 0.0) {
        return h * lv;
    }
    let center = vec3<f32>(store_voxel(rec.p, ns)) + 0.5 + 0.5 * ns;
    let lift = ray_lift;
    ray_lift = vec3<f32>(0.0);
    let approach = (params.lighting & LIGHTING_PENUMBRA_APPROACH) != 0u;
    approach_on = approach;
    approach_tan = max(tan(sky.key_radius), 1.0e-4);
    approach_min = 1.0;
    let hit = sky_shadowed(center + ns * KEY_COVER_OFFSET, sky.key_dir, KEY_RAY_LEN);
    approach_on = false;
    ray_lift = lift;
    let r = select(select(1.0, clamp(approach_min, 0.0, 1.0), approach) * exp(-absorb_tau), 0.0, hit);
    return max(h, r) * lv;
}

// The random-number dimensions of the sky rays, two a ray, above the key light's.
const SKY_DIM: u32 = 1002u;

// A sky ray's length cap in voxels: a ray that reaches it reached the sky iff it ends above
// its column's top.
const SKY_RAY_VOXELS: f32 = 512.0;

// The sky rays' normal (xyz) and lift (w) at hit `rec` with shadow normal `ns`, the bake's
// at every distance (light.wgsl's `sky_ray`): a world cube face at level 0 takes its voxel's
// 27-count gradient normal (`ns` where it vanishes) and LIFT, whatever the normal mode and the
// far normal's weight; a clip level's hit its clip normal (`rec.n`) and LIFT; an entity's hit
// `rec.n` and no lift, and so does every hit under LIGHTING_HOOK_NO_STAIR.
fn sky_ray_frame(rec: HitRecord, ns: vec3<f32>) -> vec4<f32> {
    if (rec.entity || rec.axis < 0
        || (params.lighting & LIGHTING_HOOK_NO_STAIR) != 0u) {
        return vec4<f32>(rec.n, 0.0);
    }
    if (rec.level > 0u) {
        return vec4<f32>(rec.n, LIFT);
    }
    let h = Hit(true, store_voxel(rec.p, ns), rec.axis, rec.t, rec.material);
    return vec4<f32>(gradient27_normal(h, ns), LIFT);
}

// The sky rays' visibility at hit `rec`, shadow normal `ns`, lighting pixel `px` (ADR-0070):
// the share of `sky.sky_rays` rays (`sky_ray`, about and lifted along `sky_ray_frame`'s normal,
// capped at SKY_RAY_VOXELS) that reach the sky above the horizon, each weighed by its
// transmittance through SHADOW_ABSORB materials; a ray below the horizon counts as blocked (the
// ground there is unknown, and it is rock more often than lit sky). Its expectation is the
// visibility the bake stores at the same face, so the temporal pass colours it as the baked one:
// times the sky's irradiance above the horizon about the normal. 0 with no ray.
fn sky_visibility_sample(rec: HitRecord, ns: vec3<f32>, px: vec2<u32>) -> f32 {
    let count = sky.sky_rays;
    if (count == 0u) {
        return 0.0;
    }
    let fr = sky_ray_frame(rec, ns);
    var open = 0.0;
    for (var i = 0u; i < count; i++) {
        open += sky_ray(
            rec.p,
            ns,
            fr.xyz,
            fr.w,
            rand(px, SKY_DIM + 2u * i),
            rand(px, SKY_DIM + 2u * i + 1u),
            SKY_RAY_VOXELS,
            (params.lighting & LIGHTING_COARSE_SHADOW) != 0u,
            (params.lighting & LIGHTING_SHADOW_STYLES) != 0u,
            (params.lighting & LIGHTING_HOOK_SKY_END_IS_SKY) != 0u,
        );
    }
    return open / f32(count);
}
