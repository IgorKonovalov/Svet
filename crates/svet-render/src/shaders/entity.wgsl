// The entity walk (ADR-0050): the tree over the entities' boxes, then each part's voxel grid in
// its own space, after the world march and limited by its hit. Compiled after `hitrec.wgsl`,
// which declares `entity_data` (group 0 binding 15), `ENTITIES`, `ENTITY_SLOT_MASK`,
// `ENTITY_RECORD_BITS`, `entity_f`, `entity_xform`, `entity_moved`, `prev_world` and `same_thing`.

// An entity hit: the instance's slot and generation (word 25), the ray parameter, the face
// normal in world space and the material. `found` false on a miss.
struct EntityHit {
    found: bool,
    t: f32,
    instance: u32,
    n: vec3<f32>,
    material: u32,
};

// The 3 x 3 linear part at word `w`, transposed, applied to `n`.
fn entity_xform_t(w: u32, n: vec3<f32>) -> vec3<f32> {
    return n.x * vec3<f32>(entity_f(w), entity_f(w + 1u), entity_f(w + 2u))
        + n.y * vec3<f32>(entity_f(w + 4u), entity_f(w + 5u), entity_f(w + 6u))
        + n.z * vec3<f32>(entity_f(w + 8u), entity_f(w + 9u), entity_f(w + 10u));
}

// The entry and exit parameters of `o + d t` through box `[lo, hi]` (`inv` = 1 / d), and the
// entry's axis; `x > y` when it misses.
struct Span {
    t0: f32,
    t1: f32,
    axis: i32,
};

fn entity_span(o: vec3<f32>, inv: vec3<f32>, lo: vec3<f32>, hi: vec3<f32>) -> Span {
    let a = (lo - o) * inv;
    let b = (hi - o) * inv;
    let n = min(a, b);
    let f = max(a, b);
    var axis = 0;
    if (n.y > n[axis]) { axis = 1; }
    if (n.z > n[axis]) { axis = 2; }
    return Span(n[axis], min(min(f.x, f.y), f.z), axis);
}

// Branchless slab test for `o + d t` (`inv` = 1 / d) against box `[lo, hi]` before `limit`.
// Used by the BVH node and per-part AABB skips, which do not need an entry face axis.
fn entity_hits_box(
    o: vec3<f32>,
    inv: vec3<f32>,
    lo: vec3<f32>,
    hi: vec3<f32>,
    limit: f32,
) -> bool {
    let a = (lo - o) * inv;
    let b = (hi - o) * inv;
    let n = min(a, b);
    let f = max(a, b);
    let t0 = max(max(n.x, n.y), n.z);
    let t1 = min(min(f.x, f.y), f.z);
    return t0 <= t1 && t1 >= 0.0 && t0 < limit;
}

// Bit `i` of the bit array from word `w`.
fn entity_bit(w: u32, i: u32) -> bool {
    return ((entity_data[w + (i >> 5u)] >> (i & 31u)) & 1u) != 0u;
}

// Voxel steps a part's walk takes at most: across a 64-voxel volume on all three axes.
const ENTITY_MAX_STEPS: u32 = 200u;

// The first solid voxel of instance `k` along `o + d t` for `t < limit`: the ray carried into
// the part's model voxels, a cell walk that steps over empty 4-voxel blocks.
fn entity_part(k: u32, o: vec3<f32>, d: vec3<f32>, limit: f32) -> EntityHit {
    var miss = EntityHit(false, limit, k, vec3<f32>(0.0), 0u);
    let base = ENTITY_INSTANCE_WORD + k * ENTITY_INSTANCE_WORDS;
    let vol = entity_data[base + 24u];
    let sz = entity_data[base + 28u];
    let size = vec3<i32>(
        i32(sz & 0xFFu),
        i32((sz >> 8u) & 0xFFu),
        i32((sz >> 16u) & 0xFFu),
    );
    let po = entity_xform(base, o, 1.0);
    let pd = entity_xform(base, d, 0.0);
    let inv = select(vec3<f32>(BIG), 1.0 / pd, pd != vec3<f32>(0.0));
    let span = entity_span(po, inv, vec3<f32>(0.0), vec3<f32>(size));
    let t_start = max(span.t0, 0.0);
    if (span.t0 > span.t1 || span.t1 <= 0.0 || t_start >= limit) {
        return miss;
    }
    var axis = select(-1, span.axis, span.t0 > 0.0);
    let occ = vol + entity_data[vol + 3u];
    let blk = vol + entity_data[vol + 4u];
    let idx = vol + entity_data[vol + 5u];
    let pal = vol + entity_data[vol + 6u];
    let blocks = (size + vec3<i32>(3)) >> vec3<u32>(2u);
    let p0 = po + pd * t_start;
    var v = clamp(vec3<i32>(floor(p0)), vec3<i32>(0), size - 1);
    var t = t_start;
    for (var step = 0u; step < ENTITY_MAX_STEPS; step++) {
        if (any(v < vec3<i32>(0)) || any(v >= size) || t >= limit) {
            return miss;
        }
        let b = v >> vec3<u32>(2u);
        let full = entity_bit(blk, u32(b.x + blocks.x * (b.y + blocks.y * b.z)));
        let i = u32(v.x + size.x * (v.y + size.y * v.z));
        if (full && entity_bit(occ, i)) {
            let pi = (entity_data[idx + (i >> 2u)] >> (8u * (i & 3u))) & 0xFFu;
            var n = -d;
            if (axis >= 0) {
                let np = select(vec3<f32>(0.0), vec3<f32>(-sign(pd[axis])), axis_mask(axis));
                n = normalize(entity_xform_t(base, np));
            }
            return EntityHit(true, t, entity_data[base + 25u], n, entity_data[pal + pi]);
        }
        // Leave the cell: the 4-voxel block when it is empty, else the voxel.
        let s = select(1, 4, !full);
        let cmin = (v / s) * s;
        let edge = cmin + select(vec3<i32>(0), vec3<i32>(s), pd > vec3<f32>(0.0));
        let tk = select(vec3<f32>(BIG), (vec3<f32>(edge) - po) * inv, pd != vec3<f32>(0.0));
        var a = 0;
        if (tk.y < tk[a]) { a = 1; }
        if (tk.z < tk[a]) { a = 2; }
        t = max(tk[a], t);
        let p = po + pd * t;
        // The other axes stay inside the cell's span; the exit axis steps over the edge.
        var nv = clamp(vec3<i32>(floor(p)), cmin, cmin + vec3<i32>(s - 1));
        let out = select(edge[a] - 1, edge[a], pd[a] > 0.0);
        nv = select(nv, vec3<i32>(out), axis_mask(a));
        v = nv;
        axis = a;
    }
    return miss;
}

// Set by `entity_march` when its ray enters, before `t_limit` and any hit, the box of an
// entity with a moved part (ENTITY_LEAF_MOVED; the box holds the parts now and the frame
// before); never cleared by it. The light pass clears it per pixel and reads it after the
// pixel's shadow rays: a fresh pixel's direct light may have changed under a moving shadow.
var<private> entity_fresh: bool = false;

// Set around a walk that reads only whether the ray meets an entity voxel (sky_light.wgsl's
// `entity_sun_factor`, ADR-0117): `entity_march` returns at the first voxel it meets, not the
// nearest. Clear for every other walk.
var<private> entity_first_hit: bool = false;

// The nearest entity voxel along `o + d t` for `0 <= t < t_limit` (`d` need not be unit; `t`
// is in its units; under `entity_first_hit` the first one the walk meets): the tree's boxes from the root, a fixed stack of ENTITY_STACK (deep enough
// for MAX_ENTITIES leaves, a const assert in entities/mod.rs), then each leaf's parts.
// With ENTITIES false or no entity drawn it returns at once.
fn entity_march(o: vec3<f32>, d: vec3<f32>, t_limit: f32) -> EntityHit {
    var best = EntityHit(false, t_limit, 0u, vec3<f32>(0.0), 0u);
    if (!ENTITIES) {
        return best;
    }
    if (entity_data[ENTITY_HEADER_WORD] == 0u) {
        return best;
    }
    let inv = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
    var stack: array<u32, ENTITY_STACK>;
    var top = 1;
    stack[0] = 0u;
    loop {
        if (top == 0) {
            break;
        }
        top -= 1;
        let w = stack[top] * ENTITY_NODE_WORDS;
        let lo = vec3<f32>(entity_f(w), entity_f(w + 1u), entity_f(w + 2u));
        let hi = vec3<f32>(entity_f(w + 3u), entity_f(w + 4u), entity_f(w + 5u));
        if (!entity_hits_box(o, inv, lo, hi, best.t)) {
            continue;
        }
        let a = entity_data[w + 6u];
        let b = entity_data[w + 7u];
        if ((a & ENTITY_LEAF_BIT) != 0u) {
            let first = a & ~ENTITY_LEAF_BIT;
            if ((b & ENTITY_LEAF_MOVED) != 0u) {
                entity_fresh = true;
            }
            let count = b & ~ENTITY_LEAF_MOVED;
            let leaf_ext = (hi - lo) * (1.0 / 65535.0);
            for (var k = first; k < first + count; k++) {
                // Per-part world-AABB slab rejection before world_to_part DDA (ADR-0123).
                let base = ENTITY_INSTANCE_WORD + k * ENTITY_INSTANCE_WORDS;
                if ((entity_data[base + 26u] & ENTITY_GHOST) != 0u) {
                    continue;
                }
                let ax = entity_data[base + 29u];
                let ay = entity_data[base + 30u];
                let az = entity_data[base + 31u];
                let plo = lo + leaf_ext * vec3<f32>(
                    f32(ax & 0xFFFFu),
                    f32(ay & 0xFFFFu),
                    f32(az & 0xFFFFu),
                );
                let phi = lo + leaf_ext * vec3<f32>(
                    f32(ax >> 16u),
                    f32(ay >> 16u),
                    f32(az >> 16u),
                );
                if (!entity_hits_box(o, inv, plo, phi, best.t)) {
                    continue;
                }
                let h = entity_part(k, o, d, best.t);
                if (h.found && h.t < best.t) {
                    best = h;
                    if (entity_first_hit) {
                        return best;
                    }
                }
            }
        } else if (top <= i32(ENTITY_STACK) - 2) {
            stack[top] = b;
            stack[top + 1] = a;
            top += 2;
        }
    }
    return best;
}

// Nearest semi-transparent ghost entity hit along `o + d t` for `0 <= t < t_limit`
// (Plan 0170 Phase 2).
struct GhostHit {
    found: bool,
    t: f32,
    material: u32,
    word: u32,
};

fn entity_ghost_march(o: vec3<f32>, d: vec3<f32>, t_limit: f32) -> GhostHit {
    var best = GhostHit(false, t_limit, 0u, 0u);
    if (!ENTITIES || entity_data[ENTITY_HEADER_WORD] == 0u || entity_data[ENTITY_HEADER_WORD + 4u] == 0u) {
        return best;
    }
    let inv = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
    var stack: array<u32, ENTITY_STACK>;
    var top = 1;
    stack[0] = 0u;
    loop {
        if (top == 0) {
            break;
        }
        top -= 1;
        let w = stack[top] * ENTITY_NODE_WORDS;
        let lo = vec3<f32>(entity_f(w), entity_f(w + 1u), entity_f(w + 2u));
        let hi = vec3<f32>(entity_f(w + 3u), entity_f(w + 4u), entity_f(w + 5u));
        if (!entity_hits_box(o, inv, lo, hi, best.t)) {
            continue;
        }
        let a = entity_data[w + 6u];
        let b = entity_data[w + 7u];
        if ((a & ENTITY_LEAF_BIT) != 0u) {
            let first = a & ~ENTITY_LEAF_BIT;
            let count = b & ~ENTITY_LEAF_MOVED;
            let leaf_ext = (hi - lo) * (1.0 / 65535.0);
            for (var k = first; k < first + count; k++) {
                let base = ENTITY_INSTANCE_WORD + k * ENTITY_INSTANCE_WORDS;
                let flags = entity_data[base + 26u];
                if ((flags & ENTITY_GHOST) == 0u) {
                    continue;
                }
                let ax = entity_data[base + 29u];
                let ay = entity_data[base + 30u];
                let az = entity_data[base + 31u];
                let plo = lo + leaf_ext * vec3<f32>(
                    f32(ax & 0xFFFFu),
                    f32(ay & 0xFFFFu),
                    f32(az & 0xFFFFu),
                );
                let phi = lo + leaf_ext * vec3<f32>(
                    f32(ax >> 16u),
                    f32(ay >> 16u),
                    f32(az >> 16u),
                );
                if (!entity_hits_box(o, inv, plo, phi, best.t)) {
                    continue;
                }
                let h = entity_part(k, o, d, best.t);
                if (h.found && h.t < best.t) {
                    best = GhostHit(true, h.t, h.material, flags);
                }
            }
        } else if (top <= i32(ENTITY_STACK) - 2) {
            stack[top] = b;
            stack[top + 1] = a;
            top += 2;
        }
    }
    return best;
}

// The hit buffer's record of entity hit `e` on the ray `o + d t`: its point and `t`, and the
// info word with HIT_ENTITY, the instance's slot and generation bit and no cube face (axis
// bits 0).
fn entity_pos(o: vec3<f32>, d: vec3<f32>, e: EntityHit) -> vec4<f32> {
    return vec4<f32>(o + d * e.t, e.t);
}

fn entity_info(e: EntityHit) -> vec4<u32> {
    let field = e.instance & ((1u << ENTITY_RECORD_BITS) - 1u);
    let flags = HIT_FOUND | HIT_ENTITY | (field << HIT_INSTANCE_SHIFT);
    return vec4<u32>(octa16_encode(e.n), e.material, flags);
}

// Whether any drawn part moved since the frame before (the header's fourth word).
fn entities_any_moved() -> bool {
    return entity_data[ENTITY_HEADER_WORD + 3u] != 0u;
}

// The shadow offset's scale for hit `rec`: an entity part's world voxels per model voxel
// (`coarse / detail`), else 1.
fn entity_shadow_scale(rec: HitRecord) -> f32 {
    if (!ENTITIES || !rec.entity) {
        return 1.0;
    }
    let base = ENTITY_INSTANCE_WORD + (rec.instance & ENTITY_SLOT_MASK) * ENTITY_INSTANCE_WORDS;
    return entity_f(base + 27u);
}
