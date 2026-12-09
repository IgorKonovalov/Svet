// The sun term's read (ADR-0112): the key light's horizon stored per column map cell, in the
// near map's term and the clip levels' (common.wgsl's `near_term` and `level_terms`, written by
// far_sun.wgsl), with the tops they sit beside. Composed after walk.wgsl and hitrec.wgsl into
// the hit pass (the shading normal), the light and temporal passes (key_horizon.wgsl's
// `term_key_visibility`) and the sun term's pass.
//
// A texel: bits 0..6 the key's visibility over the cell (0 to TERM_VIS_MAX), bits 6..16 the lit
// depth in the layer's level cells (a voxel near, 2^k voxels at level k): how far under the
// cell's top (lifted as the walk lifts it) the column still sees the sun, TERM_DEPTH_ALL to its
// foot; bits 16..32 the tops' normal, octahedral, a byte an axis (x low) as `round(127 p) + 128`,
// so never 0. A texel of 0 (as created, or cleared when its tile changes column) is not computed.

const TERM_VIS_MAX: f32 = 63.0;
const TERM_DEPTH_SHIFT: u32 = 6u;
const TERM_DEPTH_ALL: u32 = 1023u;
const TERM_NORMAL_SHIFT: u32 = 16u;

// The least slope `|d.z|` a read's footprint divides by (`term_footprint`): at most eight times
// a lighting pixel's edge, three layers up. A guess (Plan 0033 brief 7d).
const TERM_GRAZE_MIN: f32 = 0.125;

// The column map's texel for a column with no opaque voxel (`gpu_world::COLUMN_NONE`).
const COLUMN_NONE_I: i32 = -2147483647 - 1;

// A column texel's height: its top plus 1, -1e9 for a column with no opaque voxel.
fn column_height(top: i32) -> f32 {
    return select(f32(top) + 1.0, -1.0e9, top == COLUMN_NONE_I);
}

// The near window's footprint in voxels: its lowest corner (xy) and its highest, exclusive (zw).
fn near_footprint() -> vec4<i32> {
    let lo = params.window_min.xy * 64;
    return vec4<i32>(lo, lo + params.window_size.xy * 64);
}

// Whether column `x` lies inside the near window's footprint.
fn in_near(x: vec2<i32>) -> bool {
    let f = near_footprint();
    return all(x >= f.xy) && all(x < f.zw);
}

// The near map's mip-0 texel of column `x`, which lies inside the footprint.
fn near_texel(x: vec2<i32>) -> vec2<i32> {
    let k = x >> vec2<u32>(6u);
    let w = params.window_size.xy;
    let tile = ((k % w) + w) % w;
    return tile * COLUMN_CELLS + (x - k * 64) / COLUMN_CELL;
}

// Level `k`'s mip-0 texel of column `x`; x -1 where its window does not hold `x`.
fn level_texel(k: u32, x: vec2<i32>) -> vec2<i32> {
    let chunk = x >> vec2<u32>(6u + k);
    let rel = chunk - clip_min(k).xy;
    let w = far.window;
    if (any(rel < vec2<i32>(0)) || any(rel >= vec2<i32>(w))) {
        return vec2<i32>(-1);
    }
    let tile = ((chunk % w) + w) % w;
    return tile * COLUMN_CELLS + ((x - (chunk << vec2<u32>(6u + k))) >> vec2<u32>(k + 1u));
}

// A map cell's term, read.
struct SunTerm {
    // Whether a computed texel answered.
    found: bool,
    vis: f32,
    depth: u32,
    n: vec3<f32>,
    // The cell's height (`column_height`) and its layer's level cell edge, voxels.
    top: f32,
    cell: f32,
};

// Texel `t` packed from visibility `vis`, lit depth `depth` (level cells) and unit normal `n`.
fn term_pack(vis: f32, depth: u32, n: vec3<f32>) -> u32 {
    let p = vec2<u32>(round(clamp(octa_fold(n), vec2<f32>(-1.0), vec2<f32>(1.0)) * 127.0) + 128.0);
    let v = u32(round(clamp(vis, 0.0, 1.0) * TERM_VIS_MAX));
    return v | (min(depth, TERM_DEPTH_ALL) << TERM_DEPTH_SHIFT) | (p.x << TERM_NORMAL_SHIFT)
        | (p.y << (TERM_NORMAL_SHIFT + 8u));
}

// Texel `t` of a cell of height `top` in a layer of level cell `cell`; not found where 0.
fn term_unpack(t: u32, top: f32, cell: f32) -> SunTerm {
    let p = vec2<f32>(vec2<u32>(t >> TERM_NORMAL_SHIFT, t >> (TERM_NORMAL_SHIFT + 8u)) & vec2<u32>(0xFFu));
    return SunTerm(
        t != 0u,
        f32(t & 0x3Fu) / TERM_VIS_MAX,
        (t >> TERM_DEPTH_SHIFT) & TERM_DEPTH_ALL,
        octa_unfold((p - 128.0) / 127.0),
        top,
        cell,
    );
}

// The column a hit at `p` with face normal `nf` belongs to, read from layer `first` (0 the near
// map, k level k): half a level cell back into the solid along `nf`.
fn term_column(p: vec3<f32>, nf: vec3<f32>, first: u32) -> vec2<i32> {
    let half = 0.5 * f32(1u << first);
    return vec2<i32>(floor((p - nf * half).xy));
}

// The term of column `x` from layer `first` (0 the near map, k level k), the next coarser layer
// where a cell is not computed (the near map's next is level 1). Where none is computed: not
// found, lit with the normal up, the top and cell of the first layer that holds `x`.
fn sun_term_at(x: vec2<i32>, first: u32) -> SunTerm {
    var none = SunTerm(false, 1.0, TERM_DEPTH_ALL, vec3<f32>(0.0, 0.0, 1.0), -1.0e9, 1.0);
    var held = false;
    if (first == 0u && in_near(x)) {
        let c = near_texel(x);
        let top = column_height(textureLoad(column_map, c, 0).x);
        let t = term_unpack(textureLoad(near_term, c, 0).x, top, 1.0);
        if (t.found) {
            return t;
        }
        none.top = top;
        held = true;
    }
    for (var k = max(first, 1u); k <= far.levels; k++) {
        let c = level_texel(k, x);
        if (c.x < 0) {
            continue;
        }
        let l = i32(k - 1u);
        let top = column_height(textureLoad(level_columns, c, l, 0).x);
        let t = term_unpack(textureLoad(level_terms, c, l, 0).x, top, f32(1u << k));
        if (t.found) {
            return t;
        }
        if (!held) {
            none.top = top;
            none.cell = f32(1u << k);
            held = true;
        }
    }
    return none;
}

// The share of term `t`'s visibility at height `z` of its column: all of it to one level cell
// under the lit depth (TERM_DEPTH_ALL: the whole column), then 0 over one level cell.
fn term_lit(t: SunTerm, z: f32) -> f32 {
    if (t.depth >= TERM_DEPTH_ALL) {
        return t.vis;
    }
    return t.vis * clamp(f32(t.depth) + 1.0 - (t.top - z) / t.cell, 0.0, 1.0);
}

// The key visibility term `t` gives a hit at `p` with face normal `nf` (`own`: `t` is the hit's
// own column's): an up face whose point lifted a map cell and a half voxel lies under its own
// column's top is inside the heightfield (an overhang's floor), 0, as the walk at the hit read
// it; else the visibility within the lit depth (`term_lit`).
fn term_vis_of(t: SunTerm, p: vec3<f32>, nf: vec3<f32>, own: bool) -> f32 {
    if (own && nf.z > 0.5 && t.top > p.z + f32(COLUMN_CELL) * t.cell + 0.5) {
        return 0.0;
    }
    return term_lit(t, p.z);
}

// A lighting pixel's edge in voxels at a hit `dist` voxels along its ray (view 0's angle).
fn light_px_voxels(dist: f32) -> f32 {
    let v = params.views[0];
    let px = (v.tan_left + v.tan_right) / f32(max(v.rect.z, 1u));
    return max(dist, 1.0e-3) * px * f32(max(params.light_scale, 1u));
}

// The term read filtered at a hit: its key visibility, shading normal and whether a computed
// cell answered.
struct TermRead {
    vis: f32,
    n: vec3<f32>,
    found: bool,
};

// Layer `layer`'s term at a hit at `p` with face normal `nf`, bilinear over the four map cells
// around its column (half a level cell back along `nf`): each tap's visibility at the hit's
// height by its own lit depth (`term_vis_of`, the up face rule on the hit's own cell), each
// tap's normal by the branch the hit's own cell takes: where the hit lies within one map cell
// (two level cells) under its own column's top, the terrain's skin, the tap cell's normal; below
// it, on a wall's face, the tap normal's horizontal part (`term_wall_normal`). The normal is
// renormalised. A tap over a column with no top weighs nothing (the own cell alone where none
// has one). A tap's cell not computed reads the next coarser layer's (`sun_term_at`).
fn term_bilinear(p: vec3<f32>, nf: vec3<f32>, layer: u32) -> TermRead {
    let e = f32(COLUMN_CELL << layer);
    let x = (p - nf * (0.5 * f32(1u << layer))).xy / e;
    let own = vec2<i32>(floor(x));
    let q = x - 0.5;
    let b = vec2<i32>(floor(q));
    let f = q - floor(q);
    var taps: array<SunTerm, 4>;
    var skin = true;
    for (var i = 0; i < 4; i++) {
        let c = b + vec2<i32>(i & 1, i >> 1);
        taps[i] = sun_term_at(c * i32(COLUMN_CELL << layer), layer);
        if (all(c == own)) {
            skin = taps[i].top - p.z <= f32(COLUMN_CELL) * taps[i].cell;
        }
    }
    var out = TermRead(0.0, vec3<f32>(0.0), false);
    var w_sum = 0.0;
    for (var i = 0; i < 4; i++) {
        let o = vec2<i32>(i & 1, i >> 1);
        let t = taps[i];
        // A column with no top holds no surface: its weight goes to the others.
        let w = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1)
            * select(1.0, 0.0, t.top < -1.0e8);
        out.found = out.found || t.found;
        out.vis += w * term_vis_of(t, p, nf, all(b + o == own));
        out.n += w * select(term_wall_normal(t.n, nf), t.n, skin);
        w_sum += w;
    }
    if (w_sum <= 0.0) {
        let t = sun_term_at(own * i32(COLUMN_CELL << layer), layer);
        return TermRead(term_vis_of(t, p, nf, true), select(term_wall_normal(t.n, nf), t.n, skin), t.found);
    }
    out.vis /= w_sum;
    let l = length(out.n);
    out.n = select(vec3<f32>(0.0, 0.0, 1.0), out.n / l, l > 1.0e-6);
    return out;
}

// Where a pixel reads the term (Plan 0033 brief 7d): the point `p` where its unjittered ray
// meets the hit's face plane, that ray's `t` there and its direction `d`.
struct TermPoint {
    p: vec3<f32>,
    t: f32,
    d: vec3<f32>,
};

// The read point of a hit at `p`, `t` voxels along pixel `px`'s jittered ray, on the face plane
// `plane` of axis `axis`: where the pixel's centre ray (`pixel_ray_offset` with no offset) meets
// that plane, so a still view reads one point in every frame whatever the jitter. The hit
// itself where the axis is none, the centre ray is parallel to the plane or meets it behind the
// eye.
fn term_point(px: vec2<u32>, p: vec3<f32>, t: f32, axis: i32, plane: f32) -> TermPoint {
    let r = pixel_ray_offset(px, vec2<f32>(0.0));
    var out = TermPoint(p, t, r.d);
    if (axis < 0 || axis > 2) {
        return out;
    }
    let da = r.d[axis];
    if (da == 0.0) {
        return out;
    }
    let tc = (plane - r.o[axis]) / da;
    if (tc <= 0.0) {
        return out;
    }
    out.p = select(r.o + r.d * tc, vec3<f32>(plane), vec3<i32>(0, 1, 2) == vec3<i32>(axis));
    out.t = tc;
    return out;
}

// The lighting pixel's length in voxels along the ground at read point `c`: its edge across
// the centre ray (`light_px_voxels` at its `t`) over the ray's slope to the ground, `|d.z|`,
// held at TERM_GRAZE_MIN or more, so a grazing view reads a coarser layer (a mip's choice).
fn term_footprint(c: TermPoint) -> f32 {
    return light_px_voxels(c.t) / max(abs(c.d.z), TERM_GRAZE_MIN);
}

// The term filtered (`term_filtered`) at pixel `px`'s read point (`term_point`) of a hit at `p`,
// `t` along the jittered ray, on the plane `plane` of axis `axis` with face normal `nf`.
fn term_at_pixel(px: vec2<u32>, p: vec3<f32>, t: f32, axis: i32, plane: f32, nf: vec3<f32>, first: u32) -> TermRead {
    let c = term_point(px, p, t, axis, plane);
    return term_filtered(c.p, nf, first, term_footprint(c));
}

// The term at a hit at `p` with face normal `nf`, a lighting pixel `foot` voxels wide there,
// from layer `first` (0 the near map, k level k) or coarser: bilinear (`term_bilinear`) in the
// finest layer whose map cell spans at least `foot`, mixed linearly toward the next coarser over
// the octave, so the read moves with the footprint and has no step between layers. A level's
// cells nest in the next level's.
fn term_filtered(p: vec3<f32>, nf: vec3<f32>, first: u32, foot: f32) -> TermRead {
    let u = log2(foot / f32(COLUMN_CELL));
    let top = max(far.levels, first);
    let l = min(u32(max(ceil(u), f32(first))), top);
    let w = select(clamp(u - f32(l) + 1.0, 0.0, 1.0), 0.0, l >= top);
    var r = term_bilinear(p, nf, l);
    if (w > 0.0) {
        let c = term_bilinear(p, nf, l + 1u);
        r.vis = mix(r.vis, c.vis, w);
        r.n = normalize(mix(r.n, c.n, w) + vec3<f32>(0.0, 0.0, 1.0e-6));
        r.found = r.found || c.found;
    }
    return r;
}

// A wall face's normal from its column's cell normal `n` and its face normal `nf`: `n`'s
// horizontal part where it leans at least a tenth and faces `nf`'s side, else `nf`.
fn term_wall_normal(n: vec3<f32>, nf: vec3<f32>) -> vec3<f32> {
    let h = vec3<f32>(n.xy, 0.0);
    let l = length(h);
    if (nf.z == 0.0 && l >= 0.1 && dot(h, nf) > 0.0) {
        return h / l;
    }
    return nf;
}

// The handoff's weight at a window hit `t` voxels along its ray: `(t - (s - band)) / band` over
// the dissolve's band `[s - band, s)` before level 1's start `s` (`Params::far_seam`), 0 before
// it, with no band or no far field drawn.
fn term_handoff(t: f32) -> f32 {
    let band = params.far_seam.y;
    let s = params.far_seam.x;
    if (band <= 0.0 || s <= 0.0 || far.levels == 0u) {
        return 0.0;
    }
    return clamp((t - (s - band)) / band, 0.0, 1.0);
}
