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

// The 3 x 3 linear part at word `w`, transposed, applied to `n`: for `world_to_part`
// (`base`), `(M^-1)^T` transforms a local face normal into the world normal direction even
// under per-axis non-uniform part scale (ADR-0064; caller normalizes).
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

// Branchless slab test returning entry `t >= 0.0` against `[lo, hi]` before `limit`, or `-1.0`
// on miss. Used by front-to-back BVH traversal (`entity_march`, Plan 0190 Phase 3).
fn entity_box_entry(
    o: vec3<f32>,
    inv: vec3<f32>,
    lo: vec3<f32>,
    hi: vec3<f32>,
    limit: f32,
) -> f32 {
    let a = (lo - o) * inv;
    let b = (hi - o) * inv;
    let n = min(a, b);
    let f = max(a, b);
    let t0 = max(max(n.x, n.y), n.z);
    let t1 = min(min(f.x, f.y), f.z);
    return select(-1.0, max(t0, 0.0), t0 <= t1 && t1 >= 0.0 && t0 < limit);
}

// Branchless slab test for `o + d t` (`inv` = 1 / d) against box `[lo, hi]` before `limit`.
// Used by per-part AABB skips and ghost walks, which do not need an entry parameter.
fn entity_hits_box(
    o: vec3<f32>,
    inv: vec3<f32>,
    lo: vec3<f32>,
    hi: vec3<f32>,
    limit: f32,
) -> bool {
    return entity_box_entry(o, inv, lo, hi, limit) >= 0.0;
}

// Sparse 4x4x4 block record: 2 occupancy words (64 bits) + 16 palette-byte words (ADR-0127).
const ENTITY_BLOCK_WORDS: u32 = 18u;

// Sparse block index of 4x4x4 block `b_idx` in the volume's presence/prefix tables, or `-1`
// when empty.
fn entity_block_slot(blk: u32, pfx: u32, b_idx: u32) -> i32 {
    let bw = b_idx >> 5u;
    let bit = b_idx & 31u;
    let word = entity_data[blk + bw];
    if (((word >> bit) & 1u) == 0u) {
        return -1;
    }
    let low_mask = (1u << bit) - 1u;
    return i32(entity_data[pfx + bw] + countOneBits(word & low_mask));
}

// Occupancy of model voxel `v` inside sparse volume `vol` of `size`.
fn entity_voxel_occ(vol: u32, size: vec3<i32>, v: vec3<i32>) -> bool {
    let blocks = (size + vec3<i32>(3)) >> vec3<u32>(2u);
    let b = v >> vec3<u32>(2u);
    let b_idx = u32(b.x + blocks.x * (b.y + blocks.y * b.z));
    let slot = entity_block_slot(vol + entity_data[vol + 3u], vol + entity_data[vol + 4u], b_idx);
    if (slot < 0) {
        return false;
    }
    let bdata = vol + entity_data[vol + 5u];
    let local = u32((v.x & 3) | ((v.y & 3) << 2) | ((v.z & 3) << 4));
    let occ_w = entity_data[bdata + u32(slot) * ENTITY_BLOCK_WORDS + (local >> 5u)];
    return ((occ_w >> (local & 31u)) & 1u) != 0u;
}

// Material id of solid model voxel `v` inside sparse volume `vol` of `size`.
fn entity_voxel_mat(vol: u32, size: vec3<i32>, v: vec3<i32>) -> u32 {
    let blocks = (size + vec3<i32>(3)) >> vec3<u32>(2u);
    let b = v >> vec3<u32>(2u);
    let b_idx = u32(b.x + blocks.x * (b.y + blocks.y * b.z));
    let slot = entity_block_slot(vol + entity_data[vol + 3u], vol + entity_data[vol + 4u], b_idx);
    if (slot < 0) {
        return 0u;
    }
    let bdata = vol + entity_data[vol + 5u];
    let pal = vol + entity_data[vol + 6u];
    let local = u32((v.x & 3) | ((v.y & 3) << 2) | ((v.z & 3) << 4));
    let pi = (entity_data[bdata + u32(slot) * ENTITY_BLOCK_WORDS + 2u + (local >> 2u)]
        >> (8u * (local & 3u))) & 0xFFu;
    return entity_data[pal + pi];
}

// Voxel steps a part's walk takes at most: across a 64-voxel volume on all three axes.
const ENTITY_MAX_STEPS: u32 = 200u;

// The first solid voxel of instance `k` along `o + d t` for `t < limit`: the ray carried into
// the part's model voxels, a cell walk that skips empty 4-voxel blocks via bitwise `& -4` and
// caches the active 4x4x4 block's 64-bit occupancy mask across 1-voxel steps (Plan 0190 Phase 3).
fn entity_part(k: u32, o: vec3<f32>, d: vec3<f32>, limit: f32) -> EntityHit {
    var miss = EntityHit(false, limit, k, vec3<f32>(0.0), 0u);
    let ed_len = arrayLength(&entity_data);
    let base = ENTITY_INSTANCE_WORD + k * ENTITY_INSTANCE_WORDS;
    if (base + 31u >= ed_len) {
        return miss;
    }
    let sz = entity_data[base + 28u];
    if ((sz & ENTITY_HIDDEN) != 0u) {
        return miss;
    }
    let size = vec3<i32>(
        i32(sz & 0xFFu),
        i32((sz >> 8u) & 0xFFu),
        i32((sz >> 16u) & 0xFFu),
    );
    let variant_slot = (sz >> ENTITY_VARIANT_SHIFT) & ENTITY_VARIANT_MASK;
    let po = entity_xform(base, o, 1.0);
    let pd = entity_xform(base, d, 0.0);
    let inv = select(vec3<f32>(BIG), 1.0 / pd, pd != vec3<f32>(0.0));
    let span = entity_span(po, inv, vec3<f32>(0.0), vec3<f32>(size));
    let t_start = max(span.t0, 0.0);
    if (span.t0 > span.t1 || span.t1 <= 0.0 || t_start >= limit) {
        return miss;
    }
    var axis = select(-1, span.axis, span.t0 > 0.0);
    let vol = entity_data[base + 24u];
    if (vol + 6u >= ed_len) {
        return miss;
    }
    let blk = vol + entity_data[vol + 3u];
    let pfx = vol + entity_data[vol + 4u];
    let bdata = vol + entity_data[vol + 5u];
    let pal = vol + entity_data[vol + 6u] + variant_slot * ENTITY_PALETTE_WORDS;
    let blocks = (size + vec3<i32>(3)) >> vec3<u32>(2u);
    let p0 = po + pd * t_start;
    var v = clamp(vec3<i32>(floor(p0)), vec3<i32>(0), size - 1);
    var t = t_start;
    var skip_initial_solid = entity_skip_origin_solid && span.t0 <= 0.0;
    var cur_b: u32 = 0xFFFFFFFFu;
    var bbase: u32 = 0u;
    var occ0: u32 = 0u;
    var occ1: u32 = 0u;
    for (var step = 0u; step < ENTITY_MAX_STEPS; step++) {
        if (any(v < vec3<i32>(0)) || any(v >= size) || t >= limit) {
            return miss;
        }
        let b = v >> vec3<u32>(2u);
        let b_idx = u32(b.x + blocks.x * (b.y + blocks.y * b.z));
        if (b_idx != cur_b) {
            cur_b = b_idx;
            let slot = entity_block_slot(blk, pfx, b_idx);
            if (slot >= 0) {
                bbase = bdata + u32(slot) * ENTITY_BLOCK_WORDS;
                occ0 = entity_data[bbase];
                occ1 = entity_data[bbase + 1u];
            } else {
                bbase = 0u;
            }
        }
        let empty = bbase == 0u;
        var occ = false;
        if (!empty) {
            let local = u32((v.x & 3) | ((v.y & 3) << 2) | ((v.z & 3) << 4));
            let occ_w = select(occ0, occ1, (local >> 5u) != 0u);
            occ = ((occ_w >> (local & 31u)) & 1u) != 0u;
            if (occ && !skip_initial_solid) {
                let pi = (entity_data[bbase + 2u + (local >> 2u)] >> (8u * (local & 3u))) & 0xFFu;
                var n = -d;
                if (axis >= 0) {
                    let np = select(vec3<f32>(0.0), vec3<f32>(-sign(pd[axis])), axis_mask(axis));
                    n = normalize(entity_xform_t(base, np));
                }
                return EntityHit(true, t, entity_data[base + 25u], n, entity_data[pal + pi]);
            }
        }
        if (!occ) {
            skip_initial_solid = false;
        }
        // Leave the cell: the 4-voxel block when it is empty, else the voxel (`v >= 0`).
        let s = select(1, 4, empty);
        let cmin = select(v, v & vec3<i32>(-4), empty);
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

// Set around shadow and sky rays leaving an entity hit (`rec.entity`): when the ray's origin
// lies inside an overlapping sibling part's solid voxel (such as a rotated rig joint),
// `entity_part` steps out of that initial solid run and reports only subsequent solid voxels.
var<private> entity_skip_origin_solid: bool = false;

// The nearest entity voxel along `o + d t` for `0 <= t < t_limit` (`d` need not be unit; `t`
// is in its units; under `entity_first_hit` the first one the walk meets): the tree's boxes from the root, a fixed stack of ENTITY_STACK (deep enough
// for MAX_ENTITIES leaves, a const assert in entities/mod.rs), then each leaf's parts.
// With ENTITIES false or no entity drawn it returns at once.
fn entity_march(o: vec3<f32>, d: vec3<f32>, t_limit: f32) -> EntityHit {
    var best = EntityHit(false, t_limit, 0u, vec3<f32>(0.0), 0u);
    if (!ENTITIES) {
        return best;
    }
    let ed_len = arrayLength(&entity_data);
    if (ENTITY_HEADER_WORD + 4u >= ed_len || entity_data[ENTITY_HEADER_WORD] == 0u) {
        return best;
    }
    let inv = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
    let root_lo = vec3<f32>(entity_f(0u), entity_f(1u), entity_f(2u));
    let root_hi = vec3<f32>(entity_f(3u), entity_f(4u), entity_f(5u));
    if (!entity_hits_box(o, inv, root_lo, root_hi, best.t)) {
        return best;
    }
    let has_ghosts = entity_data[ENTITY_HEADER_WORD + 4u] != 0u;
    var stack: array<u32, ENTITY_STACK>;
    var top = 1;
    stack[0] = 0u;
    loop {
        if (top == 0) {
            break;
        }
        top -= 1;
        let w = stack[top] * ENTITY_NODE_WORDS;
        if (w + 7u >= ed_len) {
            continue;
        }
        let a = entity_data[w + 6u];
        let b = entity_data[w + 7u];
        if ((a & ENTITY_LEAF_BIT) != 0u) {
            let lo = vec3<f32>(entity_f(w), entity_f(w + 1u), entity_f(w + 2u));
            let hi = vec3<f32>(entity_f(w + 3u), entity_f(w + 4u), entity_f(w + 5u));
            if (!entity_hits_box(o, inv, lo, hi, best.t)) {
                continue;
            }
            let first = a & ~ENTITY_LEAF_BIT;
            if ((b & ENTITY_LEAF_MOVED) != 0u) {
                entity_fresh = true;
            }
            let count = b & ~ENTITY_LEAF_MOVED;
            if (count == 0u) {
                continue;
            }
            let first_base = ENTITY_INSTANCE_WORD + first * ENTITY_INSTANCE_WORDS;
            if (first_base + 31u >= ed_len) {
                continue;
            }
            if (has_ghosts) {
                if ((entity_data[first_base + 26u] & ENTITY_GHOST) != 0u) {
                    continue;
                }
            }
            let leaf_ext = (hi - lo) * (1.0 / 65535.0);
            for (var k = first; k < first + count; k++) {
                // Skip variant-hidden parts (ADR-0068) and per-part world AABBs (ADR-0123).
                let base = ENTITY_INSTANCE_WORD + k * ENTITY_INSTANCE_WORDS;
                if (base + 31u >= ed_len) {
                    break;
                }
                if ((entity_data[base + 28u] & ENTITY_HIDDEN) != 0u) {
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
            let wa = a * ENTITY_NODE_WORDS;
            let wb = b * ENTITY_NODE_WORDS;
            if (wa + 5u >= ed_len || wb + 5u >= ed_len) {
                continue;
            }
            let ta = entity_box_entry(
                o,
                inv,
                vec3<f32>(entity_f(wa), entity_f(wa + 1u), entity_f(wa + 2u)),
                vec3<f32>(entity_f(wa + 3u), entity_f(wa + 4u), entity_f(wa + 5u)),
                best.t,
            );
            let tb = entity_box_entry(
                o,
                inv,
                vec3<f32>(entity_f(wb), entity_f(wb + 1u), entity_f(wb + 2u)),
                vec3<f32>(entity_f(wb + 3u), entity_f(wb + 4u), entity_f(wb + 5u)),
                best.t,
            );
            if (ta >= 0.0 && tb >= 0.0) {
                // Push farther child first so nearer child pops first and shrinks `best.t`.
                if (ta <= tb) {
                    stack[top] = b;
                    stack[top + 1] = a;
                } else {
                    stack[top] = a;
                    stack[top + 1] = b;
                }
                top += 2;
            } else if (ta >= 0.0) {
                stack[top] = a;
                top += 1;
            } else if (tb >= 0.0) {
                stack[top] = b;
                top += 1;
            }
        }
    }
    return best;
}

// Nearest semi-transparent ghost entity hit along `o + d t` for `0 <= t < t_limit`
// (Plan 0170 Phase 2 / 3b). `wire` is true for thinned wireframe bounding-box edges.
struct GhostHit {
    found: bool,
    wire: bool,
    t: f32,
    material: u32,
    word: u32,
};

// Screen-consistent hairline width for placement wireframe bounding boxes (Plan 0170 Phase 3b):
// ~1.4 px in world voxels at ray distance `t`, clamped to `[WIRE_MIN_W, WIRE_MAX_W]` so both
// close 5x5x5 wall-light boxes and mid-distance 31x31x38 structures stay crisp and continuous
// without turning chunky up close or vanishing at range.
const WIRE_PX: f32 = 1.4;
const WIRE_MIN_W: f32 = 0.04;
const WIRE_MAX_W: f32 = 0.35;
// Maximum per-axis extent (in voxels) of an 8-corner wireframe part (`CORNER_ARM = 32`).
const WIRE_CORNER_MAX: i32 = 32;

// Whether instance `base` has an axis-aligned unit-scale `world_to_part` linear transform.
fn entity_is_axis_aligned_unit(base: u32) -> bool {
    return entity_f(base + 27u) == 1.0
        && abs(entity_f(base) - 1.0) < 1e-4
        && abs(entity_f(base + 5u) - 1.0) < 1e-4
        && abs(entity_f(base + 10u) - 1.0) < 1e-4;
}

// World-space minimum corner of an axis-aligned unit-scale part from its `world_to_part` shift.
fn entity_aligned_origin(base: u32) -> vec3<f32> {
    return vec3<f32>(
        -entity_f(base + 3u),
        -entity_f(base + 7u),
        -entity_f(base + 11u),
    );
}

// Intersects a 1-voxel-cross-section wireframe edge bar (`frame_model` / `ghost_model` <= 64)
// thinned to a screen-consistent hairline snapped to the outer edge of `[box_lo, box_hi]`.
fn entity_wire_bar(
    base: u32,
    size: vec3<i32>,
    box_lo: vec3<f32>,
    box_hi: vec3<f32>,
    p_lo: vec3<f32>,
    p_hi: vec3<f32>,
    o: vec3<f32>,
    d: vec3<f32>,
    limit: f32,
    pixel_angle: f32,
) -> EntityHit {
    var miss = EntityHit(false, limit, 0u, vec3<f32>(0.0), 0u);
    let po = entity_xform(base, o, 1.0);
    let pd = entity_xform(base, d, 0.0);
    let inv = select(vec3<f32>(BIG), 1.0 / pd, pd != vec3<f32>(0.0));
    let fsize = vec3<f32>(size);
    let coarse = entity_span(po, inv, vec3<f32>(0.0), fsize);
    let t_start = max(coarse.t0, 0.0);
    if (coarse.t0 > coarse.t1 || coarse.t1 <= 0.0 || t_start >= limit) {
        return miss;
    }
    let t_mid = 0.5 * (t_start + min(coarse.t1, limit));
    let w = clamp(t_mid * pixel_angle * WIRE_PX, WIRE_MIN_W, WIRE_MAX_W);
    let thin_axis = size == vec3<i32>(1);
    let high_side = (p_lo + p_hi) > (box_lo + box_hi);
    let blo = select(vec3<f32>(0.0), select(vec3<f32>(0.0), vec3<f32>(1.0 - w), high_side), thin_axis);
    let bhi = select(fsize, select(vec3<f32>(w), vec3<f32>(1.0), high_side), thin_axis);
    let span = entity_span(po, inv, blo, bhi);
    let t_hit = max(span.t0, 0.0);
    if (span.t0 > span.t1 || span.t1 <= 0.0 || t_hit >= limit) {
        return miss;
    }
    let vol = entity_data[base + 24u];
    return EntityHit(true, t_hit, entity_data[base + 25u], -d, entity_voxel_mat(vol, size, vec3<i32>(0)));
}

// Intersects an 8-corner large-box frame part (`frame_model` / `ghost_model` > 64) as three
// hairline corner arms meeting at the outer corner of `[box_lo, box_hi]`.
fn entity_wire_corner(
    base: u32,
    size: vec3<i32>,
    high_side: vec3<bool>,
    o: vec3<f32>,
    d: vec3<f32>,
    limit: f32,
    pixel_angle: f32,
) -> EntityHit {
    var miss = EntityHit(false, limit, 0u, vec3<f32>(0.0), 0u);
    let po = entity_xform(base, o, 1.0);
    let pd = entity_xform(base, d, 0.0);
    let inv = select(vec3<f32>(BIG), 1.0 / pd, pd != vec3<f32>(0.0));
    let fsize = vec3<f32>(size);
    let coarse = entity_span(po, inv, vec3<f32>(0.0), fsize);
    let t_start = max(coarse.t0, 0.0);
    if (coarse.t0 > coarse.t1 || coarse.t1 <= 0.0 || t_start >= limit) {
        return miss;
    }
    let alo_1 = select(vec3<f32>(0.0), fsize - vec3<f32>(1.0), high_side);
    let ahi_1 = select(vec3<f32>(1.0), fsize, high_side);
    var best_t = limit;
    var found = false;
    for (var axis = 0; axis < 3; axis++) {
        let mask = axis_mask(axis);
        let arm_lo = select(alo_1, vec3<f32>(0.0), mask);
        let arm_hi = select(ahi_1, fsize, mask);
        let arm_span = entity_span(po, inv, arm_lo, arm_hi);
        let arm_start = max(arm_span.t0, 0.0);
        if (arm_span.t0 > arm_span.t1 || arm_span.t1 <= 0.0 || arm_start >= best_t) {
            continue;
        }
        let arm_t = select(0.5 * min(arm_span.t1, best_t), arm_span.t0, arm_span.t0 > 0.0);
        let w = clamp(arm_t * pixel_angle * WIRE_PX, WIRE_MIN_W, WIRE_MAX_W);
        let clo = select(vec3<f32>(0.0), fsize - vec3<f32>(w), high_side);
        let chi = select(vec3<f32>(w), fsize, high_side);
        let blo = select(clo, vec3<f32>(0.0), mask);
        let bhi = select(chi, fsize, mask);
        let span = entity_span(po, inv, blo, bhi);
        let t_hit = max(span.t0, 0.0);
        if (span.t0 <= span.t1 && span.t1 > 0.0 && t_hit < best_t) {
            best_t = t_hit;
            found = true;
        }
    }
    if (!found) {
        return miss;
    }
    let vol = entity_data[base + 24u];
    let corner = select(vec3<i32>(0), size - vec3<i32>(1), high_side);
    return EntityHit(true, best_t, entity_data[base + 25u], -d, entity_voxel_mat(vol, size, corner));
}

fn entity_ghost_march(o: vec3<f32>, d: vec3<f32>, t_limit: f32, pixel_angle: f32) -> GhostHit {
    var best = GhostHit(false, false, t_limit, 0u, 0u);
    let ed_len = arrayLength(&entity_data);
    if (!ENTITIES || ENTITY_HEADER_WORD + 4u >= ed_len
        || entity_data[ENTITY_HEADER_WORD] == 0u || entity_data[ENTITY_HEADER_WORD + 4u] == 0u) {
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
        if (w + 7u >= ed_len) {
            continue;
        }
        let lo = vec3<f32>(entity_f(w), entity_f(w + 1u), entity_f(w + 2u));
        let hi = vec3<f32>(entity_f(w + 3u), entity_f(w + 4u), entity_f(w + 5u));
        if (!entity_hits_box(o, inv, lo, hi, best.t + 1e-3)) {
            continue;
        }
        let a = entity_data[w + 6u];
        let b = entity_data[w + 7u];
        if ((a & ENTITY_LEAF_BIT) != 0u) {
            let first = a & ~ENTITY_LEAF_BIT;
            let count = b & ~ENTITY_LEAF_MOVED;
            let first_base = ENTITY_INSTANCE_WORD + first * ENTITY_INSTANCE_WORDS;
            if (count == 0u || first_base + 31u >= ed_len || (entity_data[first_base + 26u] & ENTITY_GHOST) == 0u) {
                continue;
            }
            // Compute the current-frame wireframe bounding box `[box_lo, box_hi]` from the
            // frame parts' transforms (ignoring the leaf AABB's previous-frame union and any
            // coarse body overhang).
            let wire_bars = count == 12u || count == 13u;
            let wire_corners = count == 8u || count == 9u;
            let wire_first = first + select(0u, 1u, count == 13u || count == 9u);
            var box_lo = vec3<f32>(BIG);
            var box_hi = vec3<f32>(-BIG);
            if (wire_bars || wire_corners) {
                for (var wk = wire_first; wk < first + count; wk++) {
                    let wb = ENTITY_INSTANCE_WORD + wk * ENTITY_INSTANCE_WORDS;
                    if (wb + 31u >= ed_len) {
                        break;
                    }
                    let wsz = entity_data[wb + 28u];
                    let wsize = vec3<f32>(
                        f32(wsz & 0xFFu),
                        f32((wsz >> 8u) & 0xFFu),
                        f32((wsz >> 16u) & 0xFFu),
                    );
                    let wlo = entity_aligned_origin(wb);
                    box_lo = min(box_lo, wlo);
                    box_hi = max(box_hi, wlo + wsize);
                }
            }
            let leaf_ext = (hi - lo) * (1.0 / 65535.0);
            for (var k = first; k < first + count; k++) {
                let base = ENTITY_INSTANCE_WORD + k * ENTITY_INSTANCE_WORDS;
                if (base + 31u >= ed_len) {
                    break;
                }
                let flags = entity_data[base + 26u];
                let sz = entity_data[base + 28u];
                if ((flags & ENTITY_GHOST) == 0u || (sz & ENTITY_HIDDEN) != 0u) {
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
                let part_limit = best.t + select(0.0, 1e-3, !best.wire);
                if (!entity_hits_box(o, inv, plo, phi, part_limit)) {
                    continue;
                }
                let size = vec3<i32>(
                    i32(sz & 0xFFu),
                    i32((sz >> 8u) & 0xFFu),
                    i32((sz >> 16u) & 0xFFu),
                );
                let ones = u32(size.x == 1) + u32(size.y == 1) + u32(size.z == 1);
                let aligned = entity_is_axis_aligned_unit(base);
                if (wire_bars && k >= wire_first && ones >= 2u && aligned) {
                    let p_lo = entity_aligned_origin(base);
                    let p_hi = p_lo + vec3<f32>(size);
                    let h = entity_wire_bar(
                        base, size, box_lo, box_hi, p_lo, p_hi, o, d, part_limit, pixel_angle,
                    );
                    if (h.found) {
                        best = GhostHit(true, true, min(h.t, best.t), h.material, flags);
                    }
                    continue;
                }
                if (wire_corners && k >= wire_first && all(size <= vec3<i32>(WIRE_CORNER_MAX)) && aligned) {
                    let p_lo = entity_aligned_origin(base);
                    let p_hi = p_lo + vec3<f32>(size);
                    let touches = all(min(abs(p_lo - box_lo), abs(p_hi - box_hi)) < vec3<f32>(0.5));
                    if (touches) {
                        let vol = entity_data[base + 24u];
                        var high_side = (p_lo + p_hi) > (box_lo + box_hi);
                        let tied = abs((p_lo + p_hi) - (box_lo + box_hi)) < vec3<f32>(0.5);
                        if (any(tied)) {
                            var lo_cnt = vec3<u32>(0u);
                            var hi_cnt = vec3<u32>(0u);
                            for (var c = 0u; c < 8u; c++) {
                                let sx = i32(c & 1u);
                                let sy = i32((c >> 1u) & 1u);
                                let sz = i32((c >> 2u) & 1u);
                                let p = vec3<i32>(
                                    sx * (size.x - 1),
                                    sy * (size.y - 1),
                                    sz * (size.z - 1),
                                );
                                if (entity_voxel_occ(vol, size, p)) {
                                    lo_cnt += vec3<u32>(u32(sx == 0), u32(sy == 0), u32(sz == 0));
                                    hi_cnt += vec3<u32>(u32(sx != 0), u32(sy != 0), u32(sz != 0));
                                }
                            }
                            high_side = select(high_side, hi_cnt > lo_cnt, tied);
                        }
                        let opp = select(size - vec3<i32>(1), vec3<i32>(0), high_side);
                        let hollow = !all(size >= vec3<i32>(2)) || !entity_voxel_occ(vol, size, opp);
                        if (hollow) {
                            let h = entity_wire_corner(
                                base, size, high_side, o, d, part_limit, pixel_angle,
                            );
                            if (h.found) {
                                best = GhostHit(true, true, min(h.t, best.t), h.material, flags);
                            }
                            continue;
                        }
                    }
                }
                let body_limit = best.t - select(0.0, 1e-3, best.wire);
                let h = entity_part(k, o, d, body_limit);
                if (h.found && h.t < body_limit) {
                    best = GhostHit(true, false, h.t, h.material, flags);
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
    let flags = HIT_FOUND
        | HIT_ENTITY
        | ((field & 1023u) << HIT_INSTANCE_SHIFT)
        | ((field >> 10u) << HIT_AXIS_SHIFT);
    return vec4<u32>(octa16_encode(e.n), e.material, flags);
}

// Whether any drawn part moved since the frame before (the header's fourth word).
fn entities_any_moved() -> bool {
    if (ENTITY_HEADER_WORD + 3u >= arrayLength(&entity_data)) {
        return false;
    }
    return entity_data[ENTITY_HEADER_WORD + 3u] != 0u;
}

// The shadow offset's scale for hit `rec`: an entity part's smallest scaled world voxel extent
// (`(coarse / detail) * min(s) / 256`, ADR-0064), else 1.
fn entity_shadow_scale(rec: HitRecord) -> f32 {
    if (!ENTITIES || !rec.entity) {
        return 1.0;
    }
    let base = ENTITY_INSTANCE_WORD + (rec.instance & ENTITY_SLOT_MASK) * ENTITY_INSTANCE_WORDS;
    if (base + 27u >= arrayLength(&entity_data)) {
        return 1.0;
    }
    return entity_f(base + 27u);
}
