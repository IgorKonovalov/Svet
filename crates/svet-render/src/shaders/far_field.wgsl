// The far field in the hit pass (ADR-0028, ADR-0095): the raster record's read, its shading
// normal from the prefiltered store (sun_term.wgsl's `lit_read`), and the dissolve at level 1's start. Composed after
// walk.wgsl and sun_term.wgsl into the hit pass alone: no other walk takes the far field.
//
// The far uniform (group 0, binding 20) and `clip_min` are common.wgsl's.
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

@group(1) @binding(7) var far_plane: texture_2d<f32>;

@group(1) @binding(8) var far_record: texture_2d<u32>;

const CLIP_UNIFORM_BIT: u32 = 0x80000000u;
const FAR_FOUND_BIT: u32 = 0x80000000u;

// The hit flags' level bits (hitrec.wgsl's HIT_LEVEL_SHIFT reads them).
const FAR_LEVEL_SHIFT: u32 = 7u;

struct FarHit {
    hit: Hit,
    level: u32,
};

// Whether the far field draws this frame.
fn far_on() -> bool {
    return far.levels > 0u;
}

// Ends the near walk at level 1's start under the far field.
fn far_begin() {
    if (far_on()) {
        near_limit = far.switch_t.x;
    }
}

// Whether near hit `h` of a ray from `o` turns to level 1 (the dissolve,
// `Params::far_seam`): its level-1 cell `c` (`voxel >> 1`) has its centre `t_c` from `o` in
// the band `[s - band, s)` and `far_cell_hash(c)` under `(t_c - (s - band)) / band`; a cell
// whose centre lies at `s` or past it always turns. The weight is the cell centre's, not the
// hit's `t`: every pixel of a cell agrees under the jitter, and on an approach a cell turns once.
fn far_turns(o: vec3<f32>, h: Hit) -> bool {
    let band = params.far_seam.y;
    if (!h.found || band <= 0.0 || params.far_seam.x <= 0.0 || !far_on()) {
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

// The far field's record for pixel `px`, whose near walk ended without a hit: the raster
// pass's hit.
fn far_hit_record(px: vec2<i32>, o: vec3<f32>, d: vec3<f32>) -> FarRecord {
    var out = FarRecord(vec4<f32>(0.0, 0.0, 0.0, BIG), vec4<u32>(0u), false);
    if (!far_on()) {
        return out;
    }
    let f = far_raster_hit(px, o, d);
    if (!f.hit.found) {
        return out;
    }
    var h = f.hit;
    var n = face_normal(d, h);
    // The store's one read (ADR-0112) at the pixel's footprint under the key light: the shading
    // normal and the key's lit value, kept in the record for the temporal pass.
    let key = select(vec3<f32>(0.0, 0.0, 1.0), params.far_key.xyz, params.far_key.w > 0.0);
    let lr = lit_read(o + d * h.t, n, d, f.level, h.t, key);
    if ((params.lighting2 & LIGHTING2_HOOK_FAR_FACE) == 0u) {
        n = lr.n;
    }
    let lit = u32(round(clamp(lr.lit, 0.0, 1.0) * HIT_LIT_MAX));
    // The reading hooks (LightHooks): the face's normal and the cell's material held fixed.
    if ((params.lighting2 & LIGHTING2_HOOK_FAR_NORMAL_UP) != 0u) {
        h.axis = 2;
        n = vec3<f32>(0.0, 0.0, 1.0);
    }
    if ((params.lighting2 & LIGHTING2_HOOK_FAR_MATERIAL) != 0u) {
        h.material = 1u;
    }
    let flags = HIT_FOUND | (u32(h.axis + 1) << HIT_AXIS_SHIFT) | (f.level << FAR_LEVEL_SHIFT)
        | (lit << HIT_LIT_SHIFT);
    out.pos = vec4<f32>(o + d * h.t, h.t);
    out.info = vec4<u32>(octa16_encode(n), h.material, flags);
    out.found = true;
    return out;
}

// The raster pass's hit at pixel `px` for the ray `o + d t`: the face's plane read back and
// intersected with the ray, so `t` is the face's exact entry; a miss where it drew nothing.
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
