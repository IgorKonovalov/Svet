// The far field's walk over the clip levels (ADR-0028) and the raster record's read (ADR-0095),
// composed after walk.wgsl into the hit pass alone: no other walk takes the far field.
//
// Bindings, group 0:
//   20 uniform  far          the far field (`frame/far_field.rs`'s `FarUniform`)
// Group 1 (the hit pass's outputs):
//   7  texture  far_plane    r32float: the raster pass's face plane in voxels on its axis
//   8  texture  far_record   r32uint: the raster pass's record, FAR_FOUND_BIT with the material
//                            (bits 0..16), the face (bits 16..19: axis times 2, plus 1 facing +)
//                            and the level (bits 19..21); 0 where it drew nothing
//
// A level-`k` clip chunk (k 1 to 3) covers `64 << k` voxels, its cells `2^k` voxels on an edge,
// laid out as a full chunk's voxels: 8^3 bricks of 8^3 cells under one record. Its table entry
// is `chunk_table[table_base + (k - 1) W^3 + wrap(chunk)]`, W the level window's edge and wrap
// the coordinate modulo W per axis: ABSENT, EMPTY_BIT alone (uniform air, no record),
// CLIP_UNIFORM_BIT with the material (uniform solid, no record), or a record index (with
// EMPTY_BIT when no brick holds a solid cell).
//
// The level rule: the ray's level at `t` is the larger of its level so far and the level whose
// start `switch_t[k - 1]` `t` has passed (a hard switch at `s_k - w_k / 2`); an absent clip
// chunk sends it one level coarser at the same point; past the coarsest level's window, or past
// the far limit, it misses.

struct FarField {
    // Clip levels resident (0: no far field), the draw (FAR_MARCH or FAR_RASTER, 0 off), the
    // level windows' edge W, and the table's first level entry.
    levels: u32,
    draw: u32,
    window: i32,
    table_base: u32,
    // Each level's window minimum in its own clip chunks (xyz).
    min1: vec4<i32>,
    min2: vec4<i32>,
    min3: vec4<i32>,
    // Where levels 1, 2 and 3 start along a ray (voxels from the camera), and the far limit.
    switch_t: vec4<f32>,
};

@group(0) @binding(20) var<uniform> far: FarField;

@group(1) @binding(7) var far_plane: texture_2d<f32>;

@group(1) @binding(8) var far_record: texture_2d<u32>;

const CLIP_UNIFORM_BIT: u32 = 0x80000000u;
const FAR_MARCH: u32 = 1u;
const FAR_RASTER: u32 = 2u;
const FAR_FOUND_BIT: u32 = 0x80000000u;

// The hit flags' level bits (hitrec.wgsl's HIT_LEVEL_SHIFT reads them).
const FAR_LEVEL_SHIFT: u32 = 7u;

// The level the far walk reads its cells at.
var<private> clip_k: u32 = 1u;

struct FarHit {
    hit: Hit,
    level: u32,
};

fn clip_min(k: u32) -> vec3<i32> {
    switch k {
        case 1u: { return far.min1.xyz; }
        case 2u: { return far.min2.xyz; }
        default: { return far.min3.xyz; }
    }
}

// The level whose start `t` has passed, at least 1.
fn far_level_at(t: f32) -> u32 {
    var k = 1u;
    if (far.levels >= 2u && t >= far.switch_t.y) {
        k = 2u;
    }
    if (far.levels >= 3u && t >= far.switch_t.z) {
        k = 3u;
    }
    return k;
}

// The cell the far walk finds at voxel `v` on level `clip_k`, as `lookup_walk` answers on the
// near map: an empty cell's edge (`air` clear for an absent clip chunk), or a solid cell, a
// uniform one's material in `material` and a Full brick's record entry in `full`. A solid
// cell's `through` is its edge.
fn clip_lookup(v: vec3<i32>) -> Cell {
    let k = clip_k;
    let span = 64 << k;
    let chunk = floor_div(v, span);
    let w = far.window;
    let rel = chunk - clip_min(k);
    if (any(rel < vec3<i32>(0)) || any(rel >= vec3<i32>(w))) {
        return Cell(span, 0u, ABSENT, 0u, 0, false);
    }
    if (!walk.in_chunk || any(chunk != walk.chunk)) {
        walk.in_chunk = true;
        walk.chunk = chunk;
        walk.in_brick = false;
        walk.bits_word = ABSENT;
        let wr = ((chunk % w) + w) % w;
        if (COUNT_STEPS) {
            loads += 1u;
        }
        let e = chunk_table[far.table_base + (k - 1u) * u32(w * w * w) + u32(wr.x + w * (wr.y + w * wr.z))];
        walk.entry = e;
        walk.level = 0u;
        walk.first = 0u;
        walk.base = (e & RECORD_MASK) * RECORD_WORDS;
    }
    let e = walk.entry;
    if (e == ABSENT) {
        return Cell(span, 0u, ABSENT, 0u, 0, false);
    }
    if ((e & CLIP_UNIFORM_BIT) != 0u) {
        return Cell(0, e & MATERIAL_MASK, ABSENT, 0u, span, false);
    }
    if ((e & EMPTY_BIT) != 0u) {
        return Cell(span, 0u, ABSENT, 0u, 0, true);
    }
    let cell = 1 << k;
    let c = (v - chunk * span) >> vec3<u32>(k);
    let b = c / 8;
    if (!group_occupied(b)) {
        return Cell(16 * cell, 0u, ABSENT, 0u, 0, true);
    }
    if (!walk.in_brick || any(b != walk.brick)) {
        walk.in_brick = true;
        walk.brick = b;
        walk.brick_entry = record_word(walk.base + ENTRY_WORD + u32(b.x + 8 * (b.y + 8 * b.z)));
    }
    let entry = walk.brick_entry;
    if (entry == 0u || (entry & (FULL_BIT | TRANSLUCENT_BIT)) == TRANSLUCENT_BIT) {
        return Cell(8 * cell, 0u, ABSENT, 0u, 0, true);
    }
    if ((entry & FULL_BIT) == 0u) {
        return Cell(0, entry & MATERIAL_MASK, ABSENT, 0u, 8 * cell, false);
    }
    let l = vec3<u32>(c - b * 8);
    let i = l.x + 8u * (l.y + 8u * l.z);
    let size = mask_skip(entry & UNIT_MASK, l, i);
    if (size != 0) {
        return Cell(size * cell, 0u, ABSENT, 0u, 0, true);
    }
    return Cell(0, 0u, entry, i, cell, false);
}

// The axis of the face through which the ray entered the aligned cell of edge `size` holding
// `v`: the last of its three entry planes the ray crossed.
fn entered_axis(o: vec3<f32>, inv: vec3<f32>, d: vec3<f32>, v: vec3<i32>, size: i32) -> i32 {
    let lo = v & vec3<i32>(-size);
    let plane = lo + select(vec3<i32>(size), vec3<i32>(0), d > vec3<f32>(0.0));
    let tk = select(vec3<f32>(-BIG), (vec3<f32>(plane) - o) * inv, d != vec3<f32>(0.0));
    var k = 0;
    if (tk.y > tk[k]) { k = 1; }
    if (tk.z > tk[k]) { k = 2; }
    return k;
}

// The far walk from `t0` (level 1's start) along `o + d t`: the first solid clip cell under the
// level rule, its material read at the hit. A ray that starts inside a solid cell hits at `t0`
// with the axis of the face it entered that cell through.
fn far_march(o: vec3<f32>, d: vec3<f32>, t0: f32) -> FarHit {
    var miss = FarHit(Hit(false, vec3<i32>(0), -1, 0.0, 0u), 0u);
    if (far.levels == 0u) {
        return miss;
    }
    let inv = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
    var t = t0;
    var k = far_level_at(t);
    clip_k = k;
    reset_walk();
    var v = voxel_at(o + d * t, d);
    var axis = -1;
    for (var step = 0u; step < MAX_STEPS; step++) {
        if (COUNT_STEPS) {
            walk_steps += 1u;
        }
        if (t > far.switch_t.w) {
            return miss;
        }
        let kd = far_level_at(t);
        if (kd > k) {
            k = kd;
            clip_k = k;
            reset_walk();
        }
        let c = clip_lookup(v);
        if (c.size != 0 && !c.air) {
            // An absent clip chunk: one level coarser at the same point.
            if (k >= far.levels) {
                return miss;
            }
            k += 1u;
            clip_k = k;
            reset_walk();
            continue;
        }
        if (c.size == 0) {
            var m = c.material;
            if (c.full != ABSENT) {
                m = voxel_material(c.full, c.index);
            }
            if (axis < 0) {
                axis = entered_axis(o, inv, d, v, c.through);
            }
            return FarHit(Hit(true, v, axis, t, m), k);
        }
        let exit = exit_cell(o, d, inv, v, c.size);
        t = exit.t;
        v = exit.v;
        axis = exit.axis;
    }
    return miss;
}

// Whether the far field draws this frame.
fn far_on() -> bool {
    return far.levels > 0u && far.draw != 0u;
}

// Ends the near walk at level 1's start under the far field.
fn far_begin() {
    if (far_on()) {
        near_limit = far.switch_t.x;
    }
}

// Whether near hit `h` of a ray from `o` turns to level 1 under the raster draw (the dissolve,
// `Params::far_seam`): its level-1 cell `c` (`voxel >> 1`) has its centre `t_c` from `o` in
// the band `[s - band, s)` and `far_cell_hash(c)` under `(t_c - (s - band)) / band`; a cell
// whose centre lies at `s` or past it always turns. The weight is the cell centre's, not the
// hit's `t`: every pixel of a cell agrees under the jitter, and on an approach a cell turns once.
fn far_turns(o: vec3<f32>, h: Hit) -> bool {
    let band = params.far_seam.y;
    if (!h.found || band <= 0.0 || params.far_seam.x <= 0.0 || far.draw != FAR_RASTER || !far_on()) {
        return false;
    }
    let c = h.voxel >> vec3<u32>(1u);
    let t_c = distance(vec3<f32>(c * 2) + 1.0, o);
    let w = (t_c - (params.far_seam.x - band)) / band;
    return w > 0.0 && far_cell_hash(c) < w;
}

// Level-1 cell `c`'s hash in [0, 1): `hash_u32` chained over its three coordinates.
fn far_cell_hash(c: vec3<i32>) -> f32 {
    let u = bitcast<vec3<u32>>(c);
    return f32(hash_u32(u.x ^ hash_u32(u.y ^ hash_u32(u.z))) >> 8u) / 16777216.0;
}

// A far hit's hit-buffer texels: its position and `t`, and its face normal, material and
// flags with the level in FAR_LEVEL_SHIFT's bits.
struct FarRecord {
    pos: vec4<f32>,
    info: vec4<u32>,
    found: bool,
};

// The far field's record for pixel `px`, whose near walk ended without a hit: the march's
// or the raster pass's hit.
fn far_hit_record(px: vec2<i32>, o: vec3<f32>, d: vec3<f32>) -> FarRecord {
    var out = FarRecord(vec4<f32>(0.0, 0.0, 0.0, BIG), vec4<u32>(0u), false);
    if (!far_on()) {
        return out;
    }
    var f: FarHit;
    if (far.draw == FAR_MARCH) {
        f = far_march(o, d, far.switch_t.x);
    } else {
        f = far_raster_hit(px, o, d);
    }
    if (!f.hit.found) {
        return out;
    }
    var h = f.hit;
    var n = face_normal(d, h);
    if ((params.lighting2 & LIGHTING2_HOOK_FAR_FACE) == 0u) {
        n = clip_normal(h, f.level, n);
    }
    // The reading hooks (LightHooks): the face's normal and the cell's material held fixed.
    if ((params.lighting2 & LIGHTING2_HOOK_FAR_NORMAL_UP) != 0u) {
        h.axis = 2;
        n = vec3<f32>(0.0, 0.0, 1.0);
    }
    if ((params.lighting2 & LIGHTING2_HOOK_FAR_MATERIAL) != 0u) {
        h.material = 1u;
    }
    let flags = HIT_FOUND | (u32(h.axis + 1) << HIT_AXIS_SHIFT) | (f.level << FAR_LEVEL_SHIFT);
    out.pos = vec4<f32>(o + d * h.t, h.t);
    out.info = vec4<u32>(octa16_encode(n), h.material, flags);
    out.found = true;
    return out;
}

// A clip hit's shading normal: the occupancy gradient over the 3 x 3 x 3 cells of level `k`
// around hit `h`'s cell (walk.wgsl's `gradient27_normal` one level up), `nf` where it vanishes.
// A clip cell spans at most a pixel or two (the switch distances place it so), so its face
// flips under the jitter between the top and side of one cell where the gradient over its
// neighbours does not; the near walk's far normal weighs the same gradient in at a voxel of
// that size (`far_normal_weight` 1). Both draws reach it from the record, so it is one path.
fn clip_normal(h: Hit, k: u32, nf: vec3<f32>) -> vec3<f32> {
    clip_k = k;
    reset_walk();
    let cell = 1 << k;
    var g = vec3<f32>(0.0);
    for (var z = -1; z <= 1; z++) {
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let o = vec3<i32>(x, y, z);
                if (any(o != vec3<i32>(0)) && clip_lookup(h.voxel + o * cell).size == 0) {
                    g += vec3<f32>(o);
                }
            }
        }
    }
    return normal_from_gradient(g, nf);
}

// The raster pass's hit at pixel `px` for the ray `o + d t`: the face's plane read back and
// intersected with the ray, so `t` is the march's to rounding; a miss where it drew nothing.
fn far_raster_hit(px: vec2<i32>, o: vec3<f32>, d: vec3<f32>) -> FarHit {
    var miss = FarHit(Hit(false, vec3<i32>(0), -1, 0.0, 0u), 0u);
    let r = textureLoad(far_record, px, 0).x;
    if ((r & FAR_FOUND_BIT) == 0u) {
        return miss;
    }
    let plane = textureLoad(far_plane, px, 0).x;
    let face = (r >> 16u) & 7u;
    let axis = i32(face / 2u);
    if (d[axis] == 0.0) {
        return miss;
    }
    let t = (plane - o[axis]) / d[axis];
    let p = select(o + d * t, vec3<f32>(plane), vec3<i32>(0, 1, 2) == vec3<i32>(axis));
    return FarHit(Hit(true, voxel_at(p, d), axis, t, r & 0xFFFFu), (r >> 19u) & 3u);
}
