// Static sun-invariant prefiltered far normals (ADR-0122, Plan 0156 Phase 3): per map cell of
// clip levels 1..=3 (`level_store`, `level_store_mips` in `common.wgsl`, written by
// `far_sun.wgsl`), packed into 64 bits (`rg32uint`, 8 bytes/texel). Composed into the hit pass
// (`far_field.wgsl`, `hit.wgsl`) and `far_sun.wgsl`.
//
// Bit layout across `vec2<u32>` (low bits first, scalar shifts only):
//   bit  0       found     (1 when computed, 0 when cleared/uncomputed)
//   bit  1       nonempty  (1 when column holds solid geometry, 0 for sky)
//   bits 2..12   up normal: 2 x 5-bit `(x, y)` in [-1, 1], `z = sqrt(max(0, 1 - x^2 - y^2))`
//   bits 12..64  4 walls (+x, -x, +y, -y), 13 bits each:
//                  3-bit wall area (0..7, saturating) + 2 x 5-bit tangential normal components
//                  (outward axis reconstructed as `sign * sqrt(max(0, 1 - t0^2 - t1^2))`)

// Level `k`'s (`1..=3`) mip-0 texel of world column `x`; x -1 where its window does not hold `x`.
fn level_texel(k: u32, x: vec2<i32>) -> vec2<i32> {
    let sh = 6u + k;
    let chunk = vec2<i32>(x.x >> sh, x.y >> sh);
    let rel = chunk - clip_min(k).xy;
    let w = far.window;
    if (any(rel < vec2<i32>(0)) || any(rel >= vec2<i32>(w))) {
        return vec2<i32>(-1);
    }
    let tile = wrap_rel2(rel, clip_min_mod(k).xy, vec2<i32>(w));
    let base = vec2<i32>(chunk.x << sh, chunk.y << sh);
    let d = x - base;
    let csh = k + 1u;
    return tile * COLUMN_CELLS + vec2<i32>(d.x >> csh, d.y >> csh);
}

// The far read's footprint in voxels at a hit `dist` voxels along its ray: two render pixels.
fn light_px_voxels(dist: f32) -> f32 {
    let v = params.views[0];
    let px = (v.tan_left + v.tan_right) / f32(max(v.rect.z, 1u));
    return max(dist, 1.0e-3) * px * READ_FOOTPRINT_PX;
}

const READ_FOOTPRINT_PX: f32 = 2.0;

// The handoff's weight at a window hit `t` voxels along its ray over `[s - band, s)` before
// level 1's start `s` (`Params::far_seam`), 0 before it or with no far field drawn.
fn term_handoff(t: f32) -> f32 {
    let band = params.far_seam.y;
    let s = params.far_seam.x;
    if (band <= 0.0 || s <= 0.0 || far.levels == 0u) {
        return 0.0;
    }
    return clamp((t - (s - band)) / band, 0.0, 1.0);
}

const STORE_UP_OFF: u32 = 2u;
const STORE_WALL_OFF: u32 = 12u;
const STORE_WALL_STRIDE: u32 = 13u;
const STORE_AREA_MAX: f32 = 7.0;
// Even-span 5-bit quantization (`0..30`, center `15` -> exact `0.0`) so axis-aligned normals
// `(0, 0, 1)` and `(+-1, 0, 0)` / `(0, +-1, 0)` round-trip with zero tilt across `switch_t[0]`.
const STORE_AXIS_M: f32 = 15.0;

// The wall classes' outward directions (+x, -x, +y, -y).
const STORE_SIDES: array<vec2<i32>, 4> =
    array<vec2<i32>, 4>(vec2<i32>(1, 0), vec2<i32>(-1, 0), vec2<i32>(0, 1), vec2<i32>(0, -1));

// A map cell's static prefiltered surface normals, unpacked.
struct Store {
    found: bool,
    nonempty: bool,
    area: vec4<f32>,
    up: vec3<f32>,
    walls: array<vec3<f32>, 4>,
};

fn store_none() -> Store {
    return Store(
        false,
        false,
        vec4<f32>(0.0),
        vec3<f32>(0.0, 0.0, 1.0),
        array<vec3<f32>, 4>(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0)),
    );
}

fn vec4_set(v: vec4<f32>, k: u32, x: f32) -> vec4<f32> {
    return select(v, vec4<f32>(x), vec4<u32>(0u, 1u, 2u, 3u) == vec4<u32>(k));
}

fn bits2_get(t: vec2<u32>, off: u32, n: u32) -> u32 {
    let w = off >> 5u;
    let s = off & 31u;
    var v = select(t.y, t.x, w == 0u) >> s;
    if (w == 0u && s + n > 32u) {
        v |= t.y << (32u - s);
    }
    return v & ((1u << n) - 1u);
}

fn bits2_put(t: ptr<function, vec2<u32>>, off: u32, n: u32, v: u32) {
    let w = off >> 5u;
    let s = off & 31u;
    let x = v & ((1u << n) - 1u);
    if (w == 0u) {
        (*t).x |= x << s;
        if (s + n > 32u) {
            (*t).y |= x >> (32u - s);
        }
    } else {
        (*t).y |= x << s;
    }
}

fn quant5(v: f32) -> u32 {
    return u32(round(clamp(v, -1.0, 1.0) * STORE_AXIS_M + STORE_AXIS_M));
}

fn dequant5(q: u32) -> f32 {
    return (f32(q) - STORE_AXIS_M) / STORE_AXIS_M;
}

fn pack_hemi(t: ptr<function, vec2<u32>>, off: u32, a: f32, b: f32) {
    bits2_put(t, off, 5u, quant5(a));
    bits2_put(t, off + 5u, 5u, quant5(b));
}

fn unpack_hemi(t: vec2<u32>, off: u32) -> vec2<f32> {
    return vec2<f32>(dequant5(bits2_get(t, off, 5u)), dequant5(bits2_get(t, off + 5u, 5u)));
}

fn store_pack(s: Store) -> vec4<u32> {
    var t = vec2<u32>(0u);
    bits2_put(&t, 0u, 1u, 1u);
    bits2_put(&t, 1u, 1u, select(0u, 1u, s.nonempty));
    let up = select(vec3<f32>(0.0, 0.0, 1.0), normalize(s.up), dot(s.up, s.up) > 1.0e-8);
    pack_hemi(&t, STORE_UP_OFF, up.x, up.y);
    for (var i = 0u; i < 4u; i++) {
        let off = STORE_WALL_OFF + i * STORE_WALL_STRIDE;
        let area_q = u32(round(clamp(s.area[i], 0.0, STORE_AREA_MAX)));
        bits2_put(&t, off, 3u, area_q);
        let side = STORE_SIDES[i];
        let fallback = vec3<f32>(vec2<f32>(side), 0.0);
        let wn = select(fallback, normalize(s.walls[i]), dot(s.walls[i], s.walls[i]) > 1.0e-8);
        if (i < 2u) {
            pack_hemi(&t, off + 3u, wn.y, wn.z);
        } else {
            pack_hemi(&t, off + 3u, wn.x, wn.z);
        }
    }
    return vec4<u32>(t.x, t.y, 0u, 0u);
}

fn store_unpack_wall(t: vec2<u32>, i: u32) -> vec3<f32> {
    let off = STORE_WALL_OFF + i * STORE_WALL_STRIDE + 3u;
    let ab = unpack_hemi(t, off);
    let out_c = sqrt(max(0.0, 1.0 - dot(ab, ab)));
    let side = STORE_SIDES[i];
    if (i < 2u) {
        return vec3<f32>(f32(side.x) * out_c, ab.x, ab.y);
    }
    return vec3<f32>(ab.x, f32(side.y) * out_c, ab.y);
}

fn store_unpack(raw: vec2<u32>) -> Store {
    var s = store_none();
    s.found = (raw.x & 1u) != 0u;
    if (!s.found) {
        return s;
    }
    s.nonempty = (raw.x & 2u) != 0u;
    let up_xy = unpack_hemi(raw, STORE_UP_OFF);
    s.up = vec3<f32>(up_xy.x, up_xy.y, sqrt(max(0.0, 1.0 - dot(up_xy, up_xy))));
    for (var i = 0u; i < 4u; i++) {
        let off = STORE_WALL_OFF + i * STORE_WALL_STRIDE;
        s.area = vec4_set(s.area, i, f32(bits2_get(raw, off, 3u)));
        s.walls[i] = store_unpack_wall(raw, i);
    }
    return s;
}

struct NormalTap {
    found: bool,
    nonempty: bool,
    area: vec4<f32>,
    up: vec3<f32>,
    raw: vec2<u32>,
};

fn normal_tap(x: vec2<i32>, layer: u32) -> NormalTap {
    var out = NormalTap(false, false, vec4<f32>(0.0), vec3<f32>(0.0, 0.0, 1.0), vec2<u32>(0u));
    let k = min(layer, 3u);
    if (k == 0u || k > far.levels) {
        return out;
    }
    let c = level_texel(k, x);
    if (c.x < 0) {
        return out;
    }
    var raw = vec2<u32>(0u);
    if (layer <= 3u) {
        raw = textureLoad(level_store, c, i32(k - 1u), 0).xy;
    } else {
        let sh = layer - 3u;
        raw = textureLoad(level_store_mips, vec2<i32>(c.x >> sh, c.y >> sh), i32(layer - 4u)).xy;
    }
    out.raw = raw;
    out.found = (raw.x & 1u) != 0u;
    if (!out.found) {
        return out;
    }
    out.nonempty = (raw.x & 2u) != 0u;
    let up_xy = unpack_hemi(raw, STORE_UP_OFF);
    out.up = vec3<f32>(up_xy.x, up_xy.y, sqrt(max(0.0, 1.0 - dot(up_xy, up_xy))));
    for (var i = 0u; i < 4u; i++) {
        let off = STORE_WALL_OFF + i * STORE_WALL_STRIDE;
        out.area = vec4_set(out.area, i, f32(bits2_get(raw, off, 3u)));
    }
    return out;
}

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

struct NormalRead {
    n: vec3<f32>,
    found: bool,
};

// One clip layer's bilinear static prefiltered normal read at hit `p` with face normal `nf`
// seen along `d`, footprint `fp` voxels, record face `face` voxels. Purely geometric.
fn normal_layer(
    p: vec3<f32>,
    nf: vec3<f32>,
    d: vec3<f32>,
    fp: f32,
    face: f32,
    layer: u32,
    at_hit: bool,
) -> NormalRead {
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
    var sn = vec3<f32>(0.0);
    var og = 0.0;
    var on = vec3<f32>(0.0);
    var found = false;
    for (var i = 0; i < 4; i++) {
        let o = vec2<i32>(i & 1, i >> 1);
        let t = normal_tap((b + o) * i32(e), layer);
        if (!t.found) {
            if (all(o == own_o)) {
                return NormalRead(nf, false);
            }
            continue;
        }
        if (!t.nonempty) {
            continue;
        }
        found = true;
        let w = select(1.0 - f.x, f.x, o.x == 1) * select(1.0 - f.y, f.y, o.y == 1);
        for (var k = 0u; k < 5u; k++) {
            var m = t.up;
            var axis = vec3<f32>(0.0, 0.0, 1.0);
            var a = 4.0;
            if (k > 0u) {
                axis = vec3<f32>(vec2<f32>(STORE_SIDES[k - 1u]), 0.0);
                a = 2.0 * t.area[k - 1u];
            }
            let facing = max(dot(axis, v), 0.0);
            if (k != own && (facing <= 0.0 || a <= 0.0)) {
                continue;
            }
            if (k > 0u) {
                m = select(nf, store_unpack_wall(t.raw, k - 1u), a > 0.0);
            }
            let g = w * a * facing;
            sg += g;
            sn += g * m;
            if (k == own) {
                let mo = select(m, nf, a <= 0.0);
                let go = w * max(a, 1.0);
                og += go;
                on += go * mo;
            }
        }
    }
    if (!found) {
        return NormalRead(nf, false);
    }
    let s = select(clamp(log2(face / max(fp, 1.0e-3)), 0.0, 1.0), 0.0, og <= 0.0);
    let nv = select(nf, normalize(sn), dot(sn, sn) > 1.0e-12);
    let no = select(nf, normalize(on), dot(on, on) > 1.0e-12);
    let n = normalize(mix(nv, no, s) + vec3<f32>(0.0, 0.0, 1.0e-6));
    return NormalRead(n, true);
}

// Static sun-invariant prefiltered shading normal at hit `p`, face normal `nf`, view ray `d`,
// distance `dist`, clip level `first` (`1..=3`), minimum footprint `least`. Blends normal
// layers continuously across `switch_t[1]` and `switch_t[2]` using ray distance (never jumping
// on discrete `first` or snapping `face` up at coarser rings), falling back to `nf` where no
// clip-level normal cell is computed yet.
fn far_normal_read(p: vec3<f32>, nf: vec3<f32>, d: vec3<f32>, first: u32, dist: f32, least: f32) -> vec3<f32> {
    let fp = max(light_px_voxels(dist), least);
    let face = f32(COLUMN_CELL);
    let u = log2(fp / f32(COLUMN_CELL));
    var u_ring = 1.0;
    if (far.levels >= 2u && far.switch_t.y > 0.0) {
        u_ring += smoothstep(0.75 * far.switch_t.y, far.switch_t.y, dist);
    }
    if (far.levels >= 3u && far.switch_t.z > 0.0) {
        u_ring += smoothstep(0.75 * far.switch_t.z, far.switch_t.z, dist);
    }
    let top = select(first, 5u, far.levels >= 3u);
    let u_c = clamp(max(u + 1.0, max(u_ring, f32(first))), f32(first), f32(top));
    var l = min(u32(floor(u_c)), top);
    let w = select(clamp(u_c - f32(l), 0.0, 1.0), 0.0, l >= top);
    let at_hit = least > 0.0;
    var r = normal_layer(p, nf, d, fp, face, l, at_hit);
    while (!r.found && l < top) {
        l += 1u;
        r = normal_layer(p, nf, d, fp, face, l, at_hit);
    }
    if (w > 0.0 && l < top) {
        let c = normal_layer(p, nf, d, fp, face, l + 1u, at_hit);
        if (c.found) {
            r.n = normalize(mix(r.n, c.n, w) + vec3<f32>(0.0, 0.0, 1.0e-6));
        }
    }
    return r.n;
}
