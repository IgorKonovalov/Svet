// The prefiltered store's read (ADR-0112 as revised): the key light's horizon and the surface
// under each column map cell, stored per cell in the near map's store and the clip levels'
// (common.wgsl's `near_store`, `level_store` and `level_store_mips`, written by far_sun.wgsl),
// beside the tops. Composed after walk.wgsl and hitrec.wgsl into the hit pass (the shading
// normal), the light and temporal passes (key_horizon.wgsl's visibility, the temporal pass's
// lit value) and the sun term's pass.

// The fraction's steps and the line's value for a column lit to its foot.
const TERM_VIS_MAX: f32 = 63.0;
const TERM_DEPTH_ALL: u32 = 1023u;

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

// The far read's footprint in voxels at a hit `dist` voxels along its ray (view 0's angle): two
// render pixels (ADR-0113).
fn light_px_voxels(dist: f32) -> f32 {
    let v = params.views[0];
    let px = (v.tan_left + v.tan_right) / f32(max(v.rect.z, 1u));
    return max(dist, 1.0e-3) * px * READ_FOOTPRINT_PX;
}

// The far read's footprint in render pixels.
const READ_FOOTPRINT_PX: f32 = 2.0;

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

// The prefiltered store (ADR-0112 as revised): per map cell of the near map and each level,
// `rgba32uint`, the parts of the key's lit value that are linear in the surface under the cell.
// Per facet class (up, and the walls toward +x, -x, +y, -y, `STORE_SIDES`'s order) the mean of
// the surface cells' 27-count gradient normals with its length kept, each wall's area (its drop
// in the layer's cells, saturating), the top's visible fraction of the key's disc and the shadow
// line (the term's lit depth). Bits, low first across the four words: 0 computed (so a computed
// texel is never 0), 1..7 the fraction, 7..17 the line, 17..33 four areas of 4 bits, 33..54 the
// up mean as 3 x 7 bits, 54..126 four wall means of 3 x 6 bits; a mean's axis is
// `round(v m) + m`, `m` 63 or 31. In the two mips over level 3 (`level_store_mips`) the line is
// TERM_DEPTH_ALL and each wall mean is premultiplied by the share of its wall above the line.

const STORE_FRAC_OFF: u32 = 1u;
const STORE_LINE_OFF: u32 = 7u;
const STORE_AREA_OFF: u32 = 17u;
const STORE_UP_OFF: u32 = 33u;
const STORE_WALL_OFF: u32 = 54u;
const STORE_AREA_MAX: f32 = 15.0;
const STORE_UP_M: f32 = 63.0;
const STORE_WALL_M: f32 = 31.0;

// The wall classes' outward directions.
const STORE_SIDES: array<vec2<i32>, 4> =
    array<vec2<i32>, 4>(vec2<i32>(1, 0), vec2<i32>(-1, 0), vec2<i32>(0, 1), vec2<i32>(0, -1));

// A map cell's store, unpacked.
struct Store {
    found: bool,
    frac: f32,
    depth: u32,
    // The walls' areas in the layer's cells (+x, -x, +y, -y).
    area: vec4<f32>,
    up: vec3<f32>,
    walls: array<vec3<f32>, 4>,
};

fn store_none() -> Store {
    return Store(false, 1.0, TERM_DEPTH_ALL, vec4<f32>(0.0), vec3<f32>(0.0, 0.0, 1.0),
        array<vec3<f32>, 4>(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0)));
}

// `n` bits of `t` from bit `off` (n under 32).
fn bits_get(t: vec4<u32>, off: u32, n: u32) -> u32 {
    let w = off / 32u;
    let s = off % 32u;
    var v = t[w] >> s;
    if (s + n > 32u) {
        v |= t[w + 1u] << (32u - s);
    }
    return v & ((1u << n) - 1u);
}

// ORs `v`'s low `n` bits into `t` at bit `off`.
// Component `k` of `v` set to `x`, through a whole-vector select (FXC rejects a store to a
// vector component chosen at run time).
fn vec4_set(v: vec4<f32>, k: u32, x: f32) -> vec4<f32> {
    return select(v, vec4<f32>(x), vec4<u32>(0u, 1u, 2u, 3u) == vec4<u32>(k));
}

fn bits_put(t: ptr<function, vec4<u32>>, off: u32, n: u32, v: u32) {
    let w = off / 32u;
    let s = off % 32u;
    let x = v & ((1u << n) - 1u);
    let lane = vec4<u32>(0u, 1u, 2u, 3u);
    *t = *t | select(vec4<u32>(0u), vec4<u32>(x << s), lane == vec4<u32>(w));
    if (s + n > 32u) {
        *t = *t | select(vec4<u32>(0u), vec4<u32>(x >> (32u - s)), lane == vec4<u32>(w + 1u));
    }
}

fn store_put_vec(t: ptr<function, vec4<u32>>, off: u32, n: u32, m: f32, v: vec3<f32>) {
    let q = vec3<u32>(round(clamp(v, vec3<f32>(-1.0), vec3<f32>(1.0)) * m + m));
    bits_put(t, off, n, q.x);
    bits_put(t, off + n, n, q.y);
    bits_put(t, off + 2u * n, n, q.z);
}

fn store_get_vec(t: vec4<u32>, off: u32, n: u32, m: f32) -> vec3<f32> {
    let q = vec3<f32>(f32(bits_get(t, off, n)), f32(bits_get(t, off + n, n)), f32(bits_get(t, off + 2u * n, n)));
    return (q - m) / m;
}

fn store_pack(s: Store) -> vec4<u32> {
    var t = vec4<u32>(0u);
    bits_put(&t, 0u, 1u, 1u);
    bits_put(&t, STORE_FRAC_OFF, 6u, u32(round(clamp(s.frac, 0.0, 1.0) * TERM_VIS_MAX)));
    bits_put(&t, STORE_LINE_OFF, 10u, min(s.depth, TERM_DEPTH_ALL));
    for (var i = 0u; i < 4u; i++) {
        bits_put(&t, STORE_AREA_OFF + 4u * i, 4u, u32(round(clamp(s.area[i], 0.0, STORE_AREA_MAX))));
        store_put_vec(&t, STORE_WALL_OFF + 18u * i, 6u, STORE_WALL_M, s.walls[i]);
    }
    store_put_vec(&t, STORE_UP_OFF, 7u, STORE_UP_M, s.up);
    return t;
}

// Texel `t`; not found where it is 0.
fn store_unpack(t: vec4<u32>) -> Store {
    var s = store_none();
    s.found = (t.x & 1u) != 0u;
    if (!s.found) {
        return s;
    }
    s.frac = f32(bits_get(t, STORE_FRAC_OFF, 6u)) / TERM_VIS_MAX;
    s.depth = bits_get(t, STORE_LINE_OFF, 10u);
    for (var i = 0u; i < 4u; i++) {
        s.area = vec4_set(s.area, i, f32(bits_get(t, STORE_AREA_OFF + 4u * i, 4u)));
        s.walls[i] = store_get_vec(t, STORE_WALL_OFF + 18u * i, 6u, STORE_WALL_M);
    }
    s.up = store_get_vec(t, STORE_UP_OFF, 7u, STORE_UP_M);
    return s;
}

// Texel `t`'s fields but the wall means (`store_wall_mean` reads one): the read's unpack.
fn store_unpack_head(t: vec4<u32>) -> Store {
    var s = store_none();
    s.found = (t.x & 1u) != 0u;
    if (!s.found) {
        return s;
    }
    s.frac = f32(bits_get(t, STORE_FRAC_OFF, 6u)) / TERM_VIS_MAX;
    s.depth = bits_get(t, STORE_LINE_OFF, 10u);
    for (var i = 0u; i < 4u; i++) {
        s.area = vec4_set(s.area, i, f32(bits_get(t, STORE_AREA_OFF + 4u * i, 4u)));
    }
    s.up = store_get_vec(t, STORE_UP_OFF, 7u, STORE_UP_M);
    return s;
}

// Texel `t`'s wall mean `i` (+x, -x, +y, -y).
fn store_wall_mean(t: vec4<u32>, i: u32) -> vec3<f32> {
    return store_get_vec(t, STORE_WALL_OFF + 18u * i, 6u, STORE_WALL_M);
}

// The share of a wall of `h` layer cells of edge `cell` under a top of height `top` that lies
// above the line of lit depth `depth` (the term's ramp of one cell, `term_lit`'s).
fn store_wall_share(top: f32, h: f32, cell: f32, depth: u32) -> f32 {
    if (depth >= TERM_DEPTH_ALL || h <= 0.0) {
        return 1.0;
    }
    let line = top - (f32(depth) + 0.5) * cell;
    return clamp((top - line) / (h * cell), 0.0, 1.0);
}

// A layer's tap of the store at world column `x`: the cell's store without its wall means
// (`store_unpack_head`), its texel, its top and its layer's cell edge. Layer 0 the near map, 1 to
// 3 the levels, 4 and 5 the mips over level 3 (no top: their walls are premultiplied).
struct SunTap {
    s: Store,
    raw: vec4<u32>,
    top: f32,
    cell: f32,
};

fn sun_tap(x: vec2<i32>, layer: u32) -> SunTap {
    var out = SunTap(store_none(), vec4<u32>(0u), -1.0e9, f32(1u << layer));
    if (layer == 0u) {
        if (in_near(x)) {
            let c = near_texel(x);
            out.top = column_height(textureLoad(column_map, c, 0).x);
            out.raw = textureLoad(near_store, c, 0);
        }
        out.s = store_unpack_head(out.raw);
        return out;
    }
    let k = min(layer, 3u);
    let c = level_texel(k, x);
    if (c.x < 0 || k > far.levels) {
        return out;
    }
    if (layer <= 3u) {
        out.top = column_height(textureLoad(level_columns, c, i32(k - 1u), 0).x);
        out.raw = textureLoad(level_store, c, i32(k - 1u), 0);
    } else {
        out.top = 0.0;
        out.raw = textureLoad(level_store_mips, c >> vec2<u32>(layer - 3u), i32(layer - 4u));
    }
    out.s = store_unpack_head(out.raw);
    return out;
}

// The facet class a face of normal `nf` belongs to: 0 up, 1 to 4 the walls (+x, -x, +y, -y),
// 5 a face looking down (no class: the view's mix answers it).
fn store_class(nf: vec3<f32>) -> u32 {
    if (nf.z > 0.5) {
        return 0u;
    }
    if (nf.z < -0.5) {
        return 5u;
    }
    if (abs(nf.x) > abs(nf.y)) {
        return select(2u, 1u, nf.x > 0.0);
    }
    return select(4u, 3u, nf.y > 0.0);
}

// The visible fraction of class `k` of tap `t` at height `z`, under a footprint of `fp`
// voxels: the up class its top's; a wall's (the mips' premultiplied) the fraction times the
// share of the footprint's height on the wall that lies above the shadow line, the footprint
// centred at `z` clamped inside the wall's extent (a wall shorter than the footprint is read
// whole; a wall whose 4-bit `area` saturated at `STORE_AREA_MAX` skips the lower clamp so the
// 10-bit shadow `line` shades hits below `t.top - h`, Plan 0153 Phase 2), with a ramp of at
// least half a layer cell either side.
fn store_frac(t: SunTap, k: u32, z: f32, fp: f32) -> f32 {
    let s = t.s;
    if (k == 0u || k > 4u || s.depth >= TERM_DEPTH_ALL) {
        return s.frac;
    }
    let h = s.area[k - 1u] * t.cell;
    let r = 0.5 * min(fp, h);
    let z_hi = min(z, t.top - r);
    let zc = select(z_hi, max(z_hi, t.top - h + r), s.area[k - 1u] < STORE_AREA_MAX);
    let rr = max(r, 0.5 * t.cell);
    let line = t.top - (f32(s.depth) + 0.5) * t.cell;
    return s.frac * clamp((zc + rr - line) / (2.0 * rr), 0.0, 1.0);
}

// The visible fraction of tap `t`'s cell at height `z` of its column by the shadow line: all of
// it to one cell under the line's depth, then 0 over one cell (the term's `term_lit`).
fn store_line_frac(t: SunTap, z: f32) -> f32 {
    if (t.s.depth >= TERM_DEPTH_ALL) {
        return t.s.frac;
    }
    let line = t.top - (f32(t.s.depth) + 0.5) * t.cell;
    return t.s.frac * clamp((z - line) / t.cell + 0.5, 0.0, 1.0);
}

// The store read at a hit (ADR-0112's `lit_read`).
struct LitRead {
    // The key's lit value: the classes' visible fraction times their mean normal's cosine on
    // the live sun, weighed by area times the view's cosine.
    lit: f32,
    // The shading normal: the same weighted mean of the classes' normals, normalised.
    n: vec3<f32>,
    found: bool,
};

// One layer's bilinear read at a hit at `p` with face normal `nf` seen along `d`, the sun
// toward `l`, a footprint `fp` voxels, the record's face `face` voxels on an edge. The taps
// sit half a cell of the layer back along `nf` from the hit, or at the hit with `at_hit` (a
// stand-in record's read, `lit_read`). Per tap the
// five classes' lit values and weights (area times the view's cosine) are summed, then one
// divide; mixed toward the record's own face's class by `clamp(log2(face / fp), 0, 1)`. A tap
// over no top or not computed weighs nothing; where the tap holding the point itself is not
// computed, the layer is not read (`found` false), so a cleared tile does not take a neighbour's
// store across its edge.
fn lit_layer(p: vec3<f32>, nf: vec3<f32>, d: vec3<f32>, l: vec3<f32>, fp: f32, face: f32, layer: u32, at_hit: bool) -> LitRead {
    let e = f32(COLUMN_CELL << layer);
    let back = select(0.5 * f32(1u << min(layer, 3u)), 0.0, at_hit);
    let x = (p - nf * back).xy / e;
    let q = x - 0.5;
    let b = vec2<i32>(floor(q));
    let f = q - floor(q);
    let own_o = select(vec2<i32>(0), vec2<i32>(1), f >= vec2<f32>(0.5));
    let v = -d;
    let own = store_class(nf);
    var sg = 0.0;
    var sl = 0.0;
    var sn = vec3<f32>(0.0);
    var og = 0.0;
    var ol = 0.0;
    var on = vec3<f32>(0.0);
    var found = false;
    for (var i = 0; i < 4; i++) {
        let o = vec2<i32>(i & 1, i >> 1);
        let t = sun_tap((b + o) * i32(e), layer);
        if (!t.s.found) {
            if (all(o == own_o)) {
                return LitRead(max(dot(nf, l), 0.0), nf, false);
            }
            continue;
        }
        if (t.top < -1.0e8) {
            continue;
        }
        found = true;
        let w = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        for (var k = 0u; k < 5u; k++) {
            var m = t.s.up;
            var axis = vec3<f32>(0.0, 0.0, 1.0);
            var a = 4.0;
            if (k > 0u) {
                axis = vec3<f32>(vec2<f32>(STORE_SIDES[k - 1u]), 0.0);
                a = 2.0 * t.s.area[k - 1u];
            }
            let facing = max(dot(axis, v), 0.0);
            // A class facing away from the view or with no area weighs nothing: unless it is
            // the record's own, it is not read, and a wall with no area is not unpacked.
            if (k != own && (facing <= 0.0 || a <= 0.0)) {
                continue;
            }
            if (k > 0u) {
                m = select(nf, store_wall_mean(t.raw, k - 1u), a > 0.0);
            }
            let lit = store_frac(t, k, p.z, fp) * max(dot(m, l), 0.0);
            let g = w * a * facing;
            sg += g;
            sl += g * lit;
            sn += g * m;
            if (k == own) {
                // The own class with no area on this tap (the face is a neighbour's wall):
                // the face itself, at its point.
                let none = a <= 0.0;
                let mo = select(m, nf, none);
                let lo = select(lit, store_line_frac(t, p.z) * max(dot(nf, l), 0.0), none);
                let go = w * max(a, 1.0);
                og += go;
                ol += go * lo;
                on += go * mo;
            }
        }
    }
    if (!found) {
        return LitRead(max(dot(nf, l), 0.0), nf, false);
    }
    let s = select(clamp(log2(face / max(fp, 1.0e-3)), 0.0, 1.0), 0.0, og <= 0.0);
    let lit_v = select(0.0, sl / sg, sg > 0.0);
    let lit_o = select(0.0, ol / og, og > 0.0);
    let nv = select(nf, normalize(sn), dot(sn, sn) > 1.0e-12);
    let no = select(nf, normalize(on), dot(on, on) > 1.0e-12);
    var lit = mix(lit_v, lit_o, s);
    if (sg <= 0.0) {
        lit = lit_o;
    }
    let n = normalize(mix(nv, no, s) + vec3<f32>(0.0, 0.0, 1.0e-6));
    return LitRead(lit, n, true);
}

// The store's lit value and shading normal at a hit at `p` with face normal `nf` seen along
// `d`, `dist` voxels along its ray, from layer `first` (0 the near map, k level k) or coarser:
// bilinear (`lit_layer`) in the finest layer whose map cell spans a lighting pixel at the hit
// (`light_px_voxels`, no upscaler's mip bias), mixed toward the next coarser over the octave,
// through level 3 and its two mips; a layer where no tap weighs reads the next coarser. The
// record's face is a cell of layer `first` (a voxel near). The footprint is at least `least`
// voxels: a record's own cell where its level stands in for a finer one that has not arrived
// (far_field.wgsl), so the read weighs no own class and no line finer than the cell, and its
// taps sit at the hit, not back along the face normal (the only term of such a read that
// follows the face normal, which jumps where neighbour pixels hit a stepped face's sides); 0
// elsewhere. The cosine is on `lsun`, the live sun's direction (the shading normal does not
// depend on it). Where no layer weighs, `found` is false and `lit` the cosine alone: a reader
// of `lit` multiplies it by the horizon walk at the hit (`key_walk_visibility`,
// key_horizon.wgsl).
fn lit_read(p: vec3<f32>, nf: vec3<f32>, d: vec3<f32>, first: u32, dist: f32, lsun: vec3<f32>, least: f32) -> LitRead {
    let fp = max(light_px_voxels(dist), least);
    let face = f32(1u << first);
    let u = log2(fp / f32(COLUMN_CELL));
    let top = select(first, 5u, far.levels >= 3u);
    var l = min(u32(max(ceil(u), f32(first))), top);
    let w = select(clamp(u - f32(l) + 1.0, 0.0, 1.0), 0.0, l >= top);
    let at_hit = least > 0.0;
    var r = lit_layer(p, nf, d, lsun, fp, face, l, at_hit);
    while (!r.found && l < top) {
        l += 1u;
        r = lit_layer(p, nf, d, lsun, fp, face, l, at_hit);
    }
    if (w > 0.0 && l < top) {
        let c = lit_layer(p, nf, d, lsun, fp, face, l + 1u, at_hit);
        if (c.found) {
            r.lit = mix(r.lit, c.lit, w);
            r.n = normalize(mix(r.n, c.n, w) + vec3<f32>(0.0, 0.0, 1.0e-6));
        }
    }
    return r;
}

// The key visibility of a hit's own face at `p` with face normal `nf` from the store of its
// column in layer `first` or the next coarser computed one: the face's class's visible fraction
// at the point by the shadow line (`store_line_frac`); an up face whose point lies over a map cell
// under its column's top is inside the heightfield (an overhang's floor), 0; where no layer
// holds a computed cell, the horizon walk at the hit (`key_walk_visibility`, key_horizon.wgsl).
// A near hit (`first` 0) over a near cell not computed walks at once: its tile's tops were
// written since its walk (`SunTerms::written`), and a coarser layer's up-face test reads a
// level cell's top beside a step as an overhang.
fn store_own_visibility(p: vec3<f32>, nf: vec3<f32>, first: u32) -> f32 {
    let x = vec2<i32>(floor((p - nf * (0.5 * f32(1u << first))).xy));
    let k = store_class(nf);
    for (var layer = first; layer <= max(far.levels, first); layer++) {
        let t = sun_tap(x, layer);
        if (!t.s.found) {
            if (layer == 0u) {
                return key_walk_visibility(p, nf, first);
            }
            continue;
        }
        if (k == 0u && t.top > p.z + f32(COLUMN_CELL) * t.cell + 0.5) {
            return 0.0;
        }
        return store_line_frac(t, p.z);
    }
    return key_walk_visibility(p, nf, first);
}
