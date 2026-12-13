// The entity walk (ADR-0050): the tree over the entities' boxes, then each part's voxel grid in
// its own space, after the world march and limited by its hit.
//
// Bindings, group 0 (the world's group):
//   15 storage  entity_data   the entity mirror (`entities.rs`): the tree's nodes and header,
//                             the instances from ENTITY_INSTANCE_WORD, the pool's volumes

@group(0) @binding(15) var<storage, read> entity_data: array<u32>;

// Whether this pipeline draws entities at all. The hit and light passes have a variant with it
// false, which the frame dispatches while no part is drawn: the entity walk, its header read
// and its per-hit lookups fold away, and the pass does the work it did before entities.
override ENTITIES: bool = true;

// An instance's word 25 is `slot | generation << 9` (`entities/instances.rs`,
// INSTANCE_SLOT_BITS); the hit record keeps its low ENTITY_RECORD_BITS: the slot and the
// generation's low bit, which differs between two consecutive frames whenever the slot's
// occupant changed. A reader of the instance's words masks the slot out with ENTITY_SLOT_MASK.
const ENTITY_SLOT_MASK: u32 = 511u;
const ENTITY_RECORD_BITS: u32 = 10u;

// An entity hit: the instance's slot and generation (word 25), the ray parameter, the face
// normal in world space and the material. `found` false on a miss.
struct EntityHit {
    found: bool,
    t: f32,
    instance: u32,
    n: vec3<f32>,
    material: u32,
};

fn entity_f(w: u32) -> f32 {
    return bitcast<f32>(entity_data[w]);
}

// Row `r` (three rows from word `w`) of a 3 x 4 transform applied to point `p`.
fn entity_row(w: u32, p: vec3<f32>, one: f32) -> f32 {
    return entity_f(w) * p.x + entity_f(w + 1u) * p.y + entity_f(w + 2u) * p.z + entity_f(w + 3u) * one;
}

// The 3 x 4 transform at word `w` applied to `p`, as a point (`one` 1) or a direction (0).
fn entity_xform(w: u32, p: vec3<f32>, one: f32) -> vec3<f32> {
    return vec3<f32>(entity_row(w, p, one), entity_row(w + 4u, p, one), entity_row(w + 8u, p, one));
}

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

// Bit `i` of the bit array from word `w`.
fn entity_bit(w: u32, i: u32) -> bool {
    return ((entity_data[w + (i >> 5u)] >> (i & 31u)) & 1u) != 0u;
}

// Voxel steps a part's walk takes at most: across a 64-voxel volume on all three axes.
const ENTITY_MAX_STEPS: u32 = 200u;

// Set around the sun's entity-only walk under the soft edge (sky_light.wgsl's
// `entity_sun_factor`, ADR-0117): `entity_march` grows every box of the tree by
// ENTITY_APPROACH_PAD world voxels, `entity_part` crosses the part's box grown by
// ENTITY_APPROACH_REACH model voxels one voxel at a time, and at each empty voxel
// `entity_approach_probe` keeps in `entity_approach_min` the ray's closest pass by a solid
// voxel. Clear for every other walk, which is then the walk without it.
var<private> entity_approach_on: bool = false;

// The tangent of the key light's angular radius, set with `entity_approach_on`.
var<private> entity_approach_tan: f32;

// The smallest score a walk's probes met; the caller sets it to 1 before the walk.
var<private> entity_approach_min: f32;

// How far a probe reaches across the ray, in the part's model voxels: the penumbra is at most
// this wide whatever the distance to the face.
const ENTITY_APPROACH_REACH: i32 = 1;

// World voxels the tree's boxes grow by under `entity_approach_on`: the reach of a part at up
// to two world voxels a model voxel.
const ENTITY_APPROACH_PAD: f32 = 2.0;

// The probes of the empty model voxel `v` of a part of `size` (occupancy bits from word `occ`,
// `scale` world voxels a model voxel), the ray's point `q` in it at parameter `t` (world
// voxels from the face), `pd` the ray's direction in the part's space: the eight voxels around
// `v` across `pd`'s dominant axis; for each solid one the score is the gap from `q` to the
// voxel over the penumbra's half width there, `t entity_approach_tan`, at most the reach. A
// function of the ray alone: no random number.
fn entity_approach_probe(occ: u32, size: vec3<i32>, scale: f32, v: vec3<i32>, q: vec3<f32>, t: f32, pd: vec3<f32>) {
    let a = abs(pd);
    let k = select(select(2, 1, a.y >= a.z), 0, a.x >= a.y && a.x >= a.z);
    let eb = select(vec3<i32>(0), vec3<i32>(1), vec3<i32>(0, 1, 2) == vec3<i32>((k + 1) % 3));
    let ec = select(vec3<i32>(0), vec3<i32>(1), vec3<i32>(0, 1, 2) == vec3<i32>((k + 2) % 3));
    let width = max(min(t * entity_approach_tan, scale * f32(ENTITY_APPROACH_REACH)), 1.0e-4);
    for (var j = 0; j < 9; j++) {
        if (j == 4) {
            continue;
        }
        let p = v + eb * (j % 3 - 1) + ec * (j / 3 - 1);
        if (any(p < vec3<i32>(0)) || any(p >= size)) {
            continue;
        }
        if (!entity_bit(occ, u32(p.x + size.x * (p.y + size.y * p.z)))) {
            continue;
        }
        let lo = vec3<f32>(p);
        let gap = max(lo - q, vec3<f32>(0.0)) + max(q - (lo + 1.0), vec3<f32>(0.0));
        entity_approach_min = min(entity_approach_min, length(gap) * scale / width);
    }
}

// The first solid voxel of instance `k` along `o + d t` for `t < limit`: the ray carried into
// the part's model voxels, a cell walk that steps over empty 4-voxel blocks. Under
// `entity_approach_on` the walk crosses the box grown by the probes' reach, voxel by voxel.
fn entity_part(k: u32, o: vec3<f32>, d: vec3<f32>, limit: f32) -> EntityHit {
    var miss = EntityHit(false, limit, k, vec3<f32>(0.0), 0u);
    let base = ENTITY_INSTANCE_WORD + k * ENTITY_INSTANCE_WORDS;
    let vol = entity_data[base + 24u];
    let size = vec3<i32>(vec3<u32>(entity_data[base + 28u], entity_data[base + 29u], entity_data[base + 30u]));
    let po = entity_xform(base, o, 1.0);
    let pd = entity_xform(base, d, 0.0);
    let inv = select(vec3<f32>(BIG), 1.0 / pd, pd != vec3<f32>(0.0));
    let pad = select(0, ENTITY_APPROACH_REACH, entity_approach_on);
    let span = entity_span(po, inv, vec3<f32>(f32(-pad)), vec3<f32>(size + pad));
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
    var v = clamp(vec3<i32>(floor(p0)), vec3<i32>(-pad), size - 1 + pad);
    var t = t_start;
    for (var step = 0u; step < ENTITY_MAX_STEPS; step++) {
        if (any(v < vec3<i32>(-pad)) || any(v >= size + pad) || t >= limit) {
            return miss;
        }
        // A voxel of the grown box's rim is empty.
        var full = false;
        var i = 0u;
        if (all(v >= vec3<i32>(0)) && all(v < size)) {
            let b = v >> vec3<u32>(2u);
            full = entity_bit(blk, u32(b.x + blocks.x * (b.y + blocks.y * b.z)));
            i = u32(v.x + size.x * (v.y + size.y * v.z));
        }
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
        let s = select(1, 4, !full && !entity_approach_on);
        let cmin = (v / s) * s;
        let edge = cmin + select(vec3<i32>(0), vec3<i32>(s), pd > vec3<f32>(0.0));
        let tk = select(vec3<f32>(BIG), (vec3<f32>(edge) - po) * inv, pd != vec3<f32>(0.0));
        var a = 0;
        if (tk.y < tk[a]) { a = 1; }
        if (tk.z < tk[a]) { a = 2; }
        if (entity_approach_on) {
            let tm = 0.5 * (t + max(tk[a], t));
            entity_approach_probe(occ, size, entity_f(base + 27u), v, po + pd * tm, tm, pd);
        }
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

// The nearest entity voxel along `o + d t` for `0 <= t < t_limit` (`d` need not be unit; `t`
// is in its units): the tree's boxes from the root, a fixed stack of ENTITY_STACK (deep enough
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
        let grow = select(0.0, ENTITY_APPROACH_PAD, entity_approach_on);
        let s = entity_span(o, inv, lo - grow, hi + grow);
        if (s.t0 > s.t1 || s.t1 < 0.0 || s.t0 >= best.t) {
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
            for (var k = first; k < first + count; k++) {
                let h = entity_part(k, o, d, best.t);
                if (h.found && h.t < best.t) {
                    best = h;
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

// Whether hit `rec` is an entity's voxel whose part moved since the frame before
// (ENTITY_MOVED in its instance's flags).
fn entity_moved(rec: HitRecord) -> bool {
    if (!ENTITIES || !rec.entity) {
        return false;
    }
    let base = ENTITY_INSTANCE_WORD + (rec.instance & ENTITY_SLOT_MASK) * ENTITY_INSTANCE_WORDS;
    return (entity_data[base + 26u] & ENTITY_MOVED) != 0u;
}

// Whether any drawn part moved since the frame before (the header's fourth word).
fn entities_any_moved() -> bool {
    return entity_data[ENTITY_HEADER_WORD + 3u] != 0u;
}

// Where hit `rec` was in the frame before, in world voxels: for the voxel of a moved part, its
// point in the part's space carried through the instance's part-to-world of the frame before;
// for any other hit the point itself (a still part's two transforms are equal, and the round
// trip through them would only add rounding).
fn prev_world(rec: HitRecord) -> vec3<f32> {
    if (!entity_moved(rec)) {
        return rec.p;
    }
    let base = ENTITY_INSTANCE_WORD + (rec.instance & ENTITY_SLOT_MASK) * ENTITY_INSTANCE_WORDS;
    return entity_xform(base + 12u, entity_xform(base, rec.p, 1.0), 1.0);
}

// Whether two hit records can share history: both world hits, or both the voxels of the same
// instance slot under the same generation bit (a slot whose occupant changed between the two
// frames differs in that bit).
fn same_thing(a: HitRecord, b: HitRecord) -> bool {
    return a.entity == b.entity && a.instance == b.instance;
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
