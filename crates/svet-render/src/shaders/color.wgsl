// The voxels' colour in layers (color.rs, ADR-0090): functions of the voxel key, the hit's
// face and the material's colour row alone, with no frame index and no random stream, so the
// pattern is fixed in the world. Compiled after common.wgsl (`hash_u32`, `emission_scale`,
// `params`), mirror.wgsl (`mirror_solid_at`, the AO ramp's reads) and before
// composite.wgsl, which calls `colored_albedo` at a hit. No bindings of its own: the rows are
// words of group 0's `emission_scale` past its three blocks of EMISSION_ROWS words, the
// prelude's COLOR_WORDS a material id (`svet_render::MaterialColor::pack`):
//   0      the seed, an integer as f32
//   1      the speckle's amplitude `a` (layer 1)
//   2, 3   the drift's hue turn (signed, turns) and brightness amount (layer 2)
//   4..12  the AO ramp's dark, mid and bright colours (layer 2's arm)
//   13, 14 the ramp's t_mid and t_high; t_high 0 is no ramp
//   15     the grain's amplitude (layer 3)
// `params.color_cell` is the drift's cell in voxels (`ColorLayers::drift_cell_m`),
// `params.drift_octave_cell` its second octave's (`DRIFT_OCTAVE_CELL_M`), both at the mirror's
// voxel size;
// `params.grain_lo`, `grain_hi` and `grain_cells` the grain's fade band in output pixels a
// voxel and its cells a voxel (`ColorLayers::grain_band`, `ColorLayers::grain_cells`).

// The first colour word in `emission_scale`; a row is the prelude's COLOR_WORDS.
const COLOR_BASE: u32 = 3u * EMISSION_ROWS;

// The drift's second octave takes the row's seed xor this.
const DRIFT_OCTAVE_SALT: u32 = 0x68E31DA4u;

// The colour rows the buffer holds: the highest id set plus one, 0 with none set.
fn color_rows() -> u32 {
    return (arrayLength(&emission_scale) - COLOR_BASE) / COLOR_WORDS;
}

// Word `k` of material `m`'s row; `m` below `color_rows()`.
fn color_word(m: u32, k: u32) -> f32 {
    return emission_scale[COLOR_BASE + m * COLOR_WORDS + k];
}

// A hash of integer point `v` under `seed`: the key's three words and the seed chained.
fn color_hash(v: vec3<i32>, seed: u32) -> u32 {
    let k = bitcast<vec3<u32>>(v);
    return hash_u32(seed ^ hash_u32(k.x ^ hash_u32(k.y ^ hash_u32(k.z))));
}

// The speckle's amplitude fades to 0 as a voxel shrinks from SPECKLE_FADE_HI output pixels to
// SPECKLE_FADE_LO: one shade a voxel is a texture finer than the pixel there, which the jitter
// samples a different voxel of every frame. The factor's mean over the four shades is 1, so a
// voxel under a pixel takes the layer's mean, what a mip of the layer would hold.
const SPECKLE_FADE_LO: f32 = 1.0;
const SPECKLE_FADE_HI: f32 = 3.0;

// The speckle's shade of voxel `v` under `seed`, 0 to 3: the hash's top two bits.
fn speckle_index(v: vec3<i32>, seed: u32) -> u32 {
    return color_hash(v, seed) >> 30u;
}

// The speckle's factor of voxel `v` at amplitude `a`: `1 + a * s`, `s` one of -1, -1/3, 1/3
// and 1 by `speckle_index`.
fn speckle_factor(v: vec3<i32>, seed: u32, a: f32) -> f32 {
    let s = -1.0 + f32(speckle_index(v, seed)) * (2.0 / 3.0);
    return 1.0 + a * s;
}

// The drift's lattice value at cell corner `c` under `seed`, in [-0.5, 0.5): the hash's top 24
// bits.
fn drift_lattice(c: vec3<i32>, seed: u32) -> f32 {
    return f32(color_hash(c, seed) >> 8u) * (1.0 / 16777216.0) - 0.5;
}

// The drift's value noise at voxel `v`'s centre over cells of `cell` voxels, in [-0.5, 0.5):
// the eight lattice values of the cell holding the centre blended by smoothstep weights on
// each axis. Its slope along an axis is at most 1.5 / `cell` a voxel (smoothstep's largest
// slope, 1.5, times a lattice difference under 1), so neighbours differ by less than that.
fn drift_noise(v: vec3<i32>, cell: f32, seed: u32) -> f32 {
    let q = (vec3<f32>(v) + 0.5) / cell;
    let i = floor(q);
    let f = q - i;
    let w = f * f * (3.0 - 2.0 * f);
    let c = vec3<i32>(i);
    let x00 = mix(drift_lattice(c, seed), drift_lattice(c + vec3<i32>(1, 0, 0), seed), w.x);
    let x10 = mix(
        drift_lattice(c + vec3<i32>(0, 1, 0), seed),
        drift_lattice(c + vec3<i32>(1, 1, 0), seed),
        w.x,
    );
    let x01 = mix(
        drift_lattice(c + vec3<i32>(0, 0, 1), seed),
        drift_lattice(c + vec3<i32>(1, 0, 1), seed),
        w.x,
    );
    let x11 = mix(
        drift_lattice(c + vec3<i32>(0, 1, 1), seed),
        drift_lattice(c + vec3<i32>(1, 1, 1), seed),
        w.x,
    );
    return mix(mix(x00, x10, w.y), mix(x01, x11, w.y), w.z);
}

// The drift's brightness factor of voxel `v` at amount `amount`: `1 + amount * n`, `n` the
// value noise, so the factor spans `amount` about 1.
fn drift_brightness(v: vec3<i32>, cell: f32, seed: u32, amount: f32) -> f32 {
    return 1.0 + amount * drift_noise(v, cell, seed);
}

// `c` turned about the grey axis by `turns` of a full turn (Rodrigues' rotation): a hue shift
// that keeps the grey part, `c` itself at 0.
fn hue_turn(c: vec3<f32>, turns: f32) -> vec3<f32> {
    let k = vec3<f32>(0.57735026);
    let a = 6.2831855 * turns;
    let cs = cos(a);
    return c * cs + cross(k, c) * sin(a) + k * dot(k, c) * (1.0 - cs);
}

// The drift's noise at voxel `v` for row seed `seed`: the value noise over cells of `cell`
// voxels, in [-0.5, 0.5), plus with `octave` half of a second over cells of
// `params.drift_octave_cell` voxels, in [-0.75, 0.75) then.
fn drift_value(v: vec3<i32>, cell: f32, seed: u32, octave: bool) -> f32 {
    var n = drift_noise(v, cell, seed);
    if (octave) {
        n += 0.5 * drift_noise(v, params.drift_octave_cell, seed ^ DRIFT_OCTAVE_SALT);
    }
    return n;
}

// Colour `c` of voxel `v` under the drift of row `m`: with `n` the drift's value, its
// brightness times `1 + amount * n` and its hue turned by the row's signed turn times
// `clamp(2 n, 0, 1)`, so the brighter half of the ground turns (toward the row's dry hue) and
// the darker half keeps its own.
fn drift_color(c: vec3<f32>, m: u32, v: vec3<i32>) -> vec3<f32> {
    let seed = u32(color_word(m, 0u));
    let n = drift_value(v, params.color_cell, seed, color_flag(FLAG_COLOR_DRIFT_OCTAVE));
    let turned = hue_turn(c, color_word(m, 2u) * clamp(2.0 * n, 0.0, 1.0));
    return max(turned, vec3<f32>(0.0)) * (1.0 + color_word(m, 3u) * n);
}

// The openness of a face at in-face position `f` (0 to 1 on each of its two axes) from its 8
// neighbours one voxel out in the face plane, bit `i` of `solid` set for a solid one, `i` the
// row-major index of offsets (du, dv) in -1..=1, the centre (bit 4) unread. Each corner reads
// its two edge neighbours and its diagonal: both edges solid is closed (0), else 1 minus a
// third per solid one; the four corners blend bilinearly over `f`. All 8 air reads 1 at every
// `f`, all 8 solid 0.
fn face_openness(solid: u32, f: vec2<f32>) -> f32 {
    var corner: array<f32, 4>;
    for (var k = 0u; k < 4u; k++) {
        let su = select(-1, 1, (k & 1u) != 0u);
        let sv = select(-1, 1, (k & 2u) != 0u);
        let eu = (solid >> u32(4 + su)) & 1u;
        let ev = (solid >> u32(4 + 3 * sv)) & 1u;
        let d = (solid >> u32(4 + su + 3 * sv)) & 1u;
        corner[k] = select(1.0 - f32(eu + ev + d) / 3.0, 0.0, eu == 1u && ev == 1u);
    }
    let lo = corner[0] * (1.0 - f.x) + corner[1] * f.x;
    let hi = corner[2] * (1.0 - f.x) + corner[3] * f.x;
    return lo * (1.0 - f.y) + hi * f.y;
}

// The ramp's colour at openness `t`: dark at 0, toward mid by `smoothstep(0, t_mid, t)`, toward
// bright by `smoothstep(t_high, 1, t)`; exactly dark at 0 and exactly bright at 1. Needs
// `0 < t_mid` and `t_high < 1`.
fn ramp_color(
    t: f32,
    dark: vec3<f32>,
    mid: vec3<f32>,
    bright: vec3<f32>,
    t_mid: f32,
    t_high: f32,
) -> vec3<f32> {
    let a = smoothstep(0.0, t_mid, t);
    let b = smoothstep(t_high, 1.0, t);
    let c = dark * (1.0 - a) + mid * a;
    return c * (1.0 - b) + bright * b;
}

// The two in-face axes of a face whose normal's largest component is on axis `axis`.
fn face_axes(axis: u32) -> vec2<u32> {
    return vec2<u32>((axis + 1u) % 3u, (axis + 2u) % 3u);
}

// The solid bits `face_openness` reads for the face of voxel `v` with outward normal `nf`:
// the 8 voxels around `v + n` in the face plane, through `mirror_solid_at`.
fn face_solid_bits(v: vec3<i32>, axis: u32, n: vec3<i32>) -> u32 {
    let ax = face_axes(axis);
    let out = v + n;
    // The offset is built by whole-vector selects against the axis index: FXC (D3D12) refuses
    // a store to a vector component chosen at run time.
    let k = vec3<u32>(0u, 1u, 2u);
    var bits = 0u;
    for (var dv = -1; dv <= 1; dv++) {
        for (var du = -1; du <= 1; du++) {
            if (du == 0 && dv == 0) {
                continue;
            }
            let o = select(vec3<i32>(0), vec3<i32>(du), k == vec3<u32>(ax.x))
                + select(vec3<i32>(0), vec3<i32>(dv), k == vec3<u32>(ax.y));
            if (mirror_solid_at(out + o)) {
                bits |= 1u << u32(4 + du + 3 * dv);
            }
        }
    }
    return bits;
}

// Row `m`'s ramp colour at a hit at `p` on the face of voxel `v` with normal `nf`.
fn ao_ramp_at(m: u32, v: vec3<i32>, p: vec3<f32>, nf: vec3<f32>) -> vec3<f32> {
    let face = face_of(nf);
    let axis = u32(face.w);
    let n = face.xyz;
    let ax = face_axes(axis);
    let local = clamp(p - vec3<f32>(v), vec3<f32>(0.0), vec3<f32>(1.0));
    let t = face_openness(face_solid_bits(v, axis, n), vec2<f32>(local[ax.x], local[ax.y]));
    return ramp_color(
        t,
        vec3<f32>(color_word(m, 4u), color_word(m, 5u), color_word(m, 6u)),
        vec3<f32>(color_word(m, 7u), color_word(m, 8u), color_word(m, 9u)),
        vec3<f32>(color_word(m, 10u), color_word(m, 11u), color_word(m, 12u)),
        color_word(m, 13u),
        color_word(m, 14u),
    );
}

// The grain's lattice takes the row's seed xor this.
const GRAIN_SALT: u32 = 0x2C1B3C6Du;

// A layer's fade at a voxel spanning `px` output pixels over the band [`lo`, `hi`]: exactly
// 0 at or below `lo`, exactly 1 at or over `hi`, a smoothstep between (a step at `lo` when the
// band is empty).
fn footprint_fade(px: f32, lo: f32, hi: f32) -> f32 {
    if (px <= lo) {
        return 0.0;
    }
    if (px >= hi) {
        return 1.0;
    }
    return smoothstep(lo, hi, px);
}

// The grain's value noise at in-face position `q` (in grain cells, on the face's two axes) of
// the face plane `plane` on axis `axis`, in [-1, 1): the four lattice values of the cell
// holding `q`, hashed with the plane and the axis, blended by smoothstep weights. A lattice
// point reads its own value, so the noise spans the lattice's range.
fn grain_noise(q: vec2<f32>, axis: u32, plane: i32, seed: u32) -> f32 {
    let i = floor(q);
    let f = q - i;
    let w = f * f * (3.0 - 2.0 * f);
    let c = vec2<i32>(i);
    let s = seed ^ GRAIN_SALT ^ hash_u32(axis);
    let l00 = drift_lattice(vec3<i32>(c, plane), s);
    let l10 = drift_lattice(vec3<i32>(c + vec2<i32>(1, 0), plane), s);
    let l01 = drift_lattice(vec3<i32>(c + vec2<i32>(0, 1), plane), s);
    let l11 = drift_lattice(vec3<i32>(c + vec2<i32>(1, 1), plane), s);
    return 2.0 * mix(mix(l00, l10, w.x), mix(l01, l11, w.x), w.y);
}

// The grain's factor at a hit at `p` on the face of voxel `v` with outward axis normal `n`
// (one component +-1 on `axis`), the voxel spanning `px` output pixels: `1 + a * w * n`,
// `n` the noise at `cells` cells a voxel over the face plane's world position and `w` the
// fade over [`lo`, `hi`]. Exactly 1 at or below `lo`. The pattern is fixed in the world: the
// face plane's position and the in-plane position alone, no frame index.
fn grain_factor(
    p: vec3<f32>,
    v: vec3<i32>,
    axis: u32,
    n: vec3<i32>,
    seed: u32,
    a: f32,
    px: f32,
    lo: f32,
    hi: f32,
    cells: f32,
) -> f32 {
    let w = footprint_fade(px, lo, hi);
    if (w == 0.0) {
        return 1.0;
    }
    let ax = face_axes(axis);
    let plane = v[axis] + max(n[axis], 0);
    let q = vec2<f32>(p[ax.x], p[ax.y]) * cells;
    return 1.0 + a * w * grain_noise(q, axis, plane, seed);
}

// The face of voxel `v` a hit with normal `nf` is on: its axis and its outward axis normal.
fn face_of(nf: vec3<f32>) -> vec4<i32> {
    let an = abs(nf);
    let axis = select(select(2u, 1u, an.y >= an.z), 0u, an.x >= an.y && an.x >= an.z);
    // A whole-vector select, not a store through `n[axis]` (FXC refuses a runtime component store).
    let n = select(
        vec3<i32>(0),
        vec3<i32>(select(-1, 1, nf[axis] > 0.0)),
        vec3<u32>(0u, 1u, 2u) == vec3<u32>(axis),
    );
    return vec4<i32>(n, i32(axis));
}

// Whether layer bit `flag` is on this frame.
fn color_flag(flag: u32) -> bool {
    return (params.flags & flag) != 0u;
}

// Whether row `m` gives the drift an amount, and the ramp its thresholds.
fn row_drifts(m: u32) -> bool {
    return color_word(m, 2u) != 0.0 || color_word(m, 3u) != 0.0;
}

fn row_ramps(m: u32) -> bool {
    return color_word(m, 14u) > 0.0;
}

fn row_grains(m: u32) -> bool {
    return color_word(m, 15u) != 0.0;
}

// Whether material `m`'s albedo takes a layer this frame: a layer's flag set and a row for `m`
// that gives that layer an amplitude.
fn color_on(m: u32) -> bool {
    if (m >= color_rows()) {
        return false;
    }
    return (color_flag(FLAG_COLOR_SPECKLE) && color_word(m, 1u) != 0.0)
        || (color_flag(FLAG_COLOR_DRIFT) && row_drifts(m))
        || (color_flag(FLAG_COLOR_RAMP) && row_ramps(m))
        || (color_flag(FLAG_COLOR_GRAIN) && row_grains(m));
}

// Distance handoff weight for `ao_ramp` across `[s - band, s)` (Plan 0153 Phase 3): 1 before
// the dissolve band, smoothly fading to 0 at `s` so `Rich`'s near-only `ao_ramp` blends
// cleanly to the base albedo (neutral factor 1.0) across `switch_t[0]`.
fn ao_ramp_handoff(t: f32, s: f32, band: f32) -> f32 {
    if (band <= 0.0 || s <= 0.0) {
        return 1.0;
    }
    return 1.0 - smoothstep(s - band, s, t);
}

// Frame-level `ao_ramp` handoff weight at ray distance `t`: 1 when no far field is drawn.
fn ao_ramp_fade(t: f32) -> f32 {
    if (far.levels == 0u) {
        return 1.0;
    }
    return ao_ramp_handoff(t, params.far_seam.x, params.far_seam.y);
}

// Material `m`'s albedo `base` at a hit at `p` (distance `t` along its ray) on the face of
// voxel `v` with normal `nf`, the voxel spanning `px` output pixels, under the layers
// `color_on` finds: the ramp's colour blended toward `base` across `params.far_seam`
// (`ao_ramp_fade`), times the speckle's factor (faded by `px`) and the grain's, then the drift.
// A caller tests `color_on` first; with it false the albedo is `base`.
fn colored_albedo(
    base: vec3<f32>,
    m: u32,
    v: vec3<i32>,
    p: vec3<f32>,
    nf: vec3<f32>,
    px: f32,
    t: f32,
) -> vec3<f32> {
    var c = base;
    if (color_flag(FLAG_COLOR_RAMP) && row_ramps(m)) {
        let rw = ao_ramp_fade(t);
        if (rw > 0.0) {
            c = mix(base, ao_ramp_at(m, v, p, nf), rw);
        }
    }
    if (color_flag(FLAG_COLOR_SPECKLE)) {
        let a = color_word(m, 1u) * footprint_fade(px, SPECKLE_FADE_LO, SPECKLE_FADE_HI);
        c *= speckle_factor(v, u32(color_word(m, 0u)), a);
    }
    if (color_flag(FLAG_COLOR_GRAIN) && row_grains(m)) {
        let face = face_of(nf);
        c *= grain_factor(
            p,
            v,
            u32(face.w),
            face.xyz,
            u32(color_word(m, 0u)),
            color_word(m, 15u),
            px,
            params.grain_lo,
            params.grain_hi,
            params.grain_cells,
        );
    }
    if (color_flag(FLAG_COLOR_DRIFT) && row_drifts(m)) {
        c = drift_color(c, m, v);
    }
    return c;
}

// Energy-neutral grass root/mid/tip/tone shading anchored to the host `GRASS` voxel's evaluated
// albedo, 5 botanical wildflower blossom hues (`Plan 0127`), canopy leaf fringe inner/outer
// variation (`12..=13`) and hanging vine/moss stem/tip shading (`14..=15`, `Plan 0174`).
fn subvoxel_shade_albedo(base: vec3<f32>, variant: u32) -> vec3<f32> {
    switch variant {
        case 1u: { return base * vec3<f32>(0.82, 0.84, 0.80); }
        case 2u: { return base * vec3<f32>(0.97, 0.99, 0.96); }
        case 3u: { return base * vec3<f32>(1.04, 1.05, 0.96); }
        case 4u: { return base * vec3<f32>(0.88, 0.96, 0.88); }
        case 5u: { return base * vec3<f32>(1.06, 1.01, 0.86); }
        case 6u: { return base * vec3<f32>(0.84, 0.94, 0.80); }
        case 7u: { return vec3<f32>(0.82, 0.80, 0.72); }  // white daisy
        case 8u: { return vec3<f32>(0.82, 0.64, 0.14); }  // golden buttercup / daisy center
        case 9u: { return vec3<f32>(0.30, 0.42, 0.78); }  // violet-blue cornflower
        case 10u: { return vec3<f32>(0.74, 0.20, 0.18); } // warm poppy / wild rose
        case 11u: { return vec3<f32>(0.74, 0.56, 0.68); } // pale clover / lavender-pink
        case 12u: { return base; }                        // canopy leaf inner / 10 cm sway match
        case 13u: { return base * vec3<f32>(1.06, 1.09, 0.93); } // sunlit canopy leaf fringe tip
        case 14u: { return base * vec3<f32>(0.78, 0.85, 0.76); } // hanging vine / moss stem
        default: { return base * vec3<f32>(1.04, 1.10, 0.88); }  // hanging vine / moss sunlit tip
    }
}
