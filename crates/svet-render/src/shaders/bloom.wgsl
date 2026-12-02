// The bloom chain (ADR-0096): over the tone pass's input (FSR 2's accumulated output, or the
// composite's colour with the upscaler bypassed), linear radiance pre-exposed by the frame's
// exposure, at the output size. Four entry points, one source, no prelude:
//   bloom_threshold  the input through the soft knee, 13-tap downsampled to level 1 (half size),
//                    each tap's texels weighted by 1 / (1 + luma) when `karis` is set; a texel
//                    whose hit record holds no surface (sky, the sun's disc) passes nothing
//   bloom_down       level i - 1 to level i (half its size) by the same 13-tap filter, plain
//   bloom_up         level i's sum: level i plus the 3 x 3 tent upsample of level i + 1's sum
//   bloom_add        the input plus `scale` times the tent upsample of level 1's sum, into the
//                    bloomed image the tone pass reads in its stead
//
// Every read is a `textureLoad` clamped to the source's edge, a bilinear sample made of four
// loads: the input may be rgba32float, which core WebGPU does not filter.
//
// Bindings, group 0:
//   0  texture_2d<f32>   bloom_src   the level read (the input for the threshold and the add)
//   1  texture_2d<f32>   bloom_low   the lower level's sum the up and add passes upsample
//   2  storage texture   bloom_dst   rgba16float, write: the level, the sum or the bloomed image
//   3  uniform           bloom       BloomUniform (frame/bloom.rs)
//   4  texture_2d<u32>   bloom_hit   this frame's hit records at the internal size (flags in w);
//                                    the threshold pass alone reads it

struct BloomUniform {
    // Exposed luminance where the knee is centred.
    threshold: f32,
    // Half the knee's width: zero below threshold - knee, the full luminance - threshold above
    // threshold + knee, a quadratic between.
    knee: f32,
    // The added term's scale: strength over the level count.
    scale: f32,
    // 1: the threshold pass weights each tap's texels by 1 / (1 + luma) (Karis's average).
    karis: u32,
}

@group(0) @binding(0) var bloom_src: texture_2d<f32>;
@group(0) @binding(1) var bloom_low: texture_2d<f32>;
@group(0) @binding(2) var bloom_dst: texture_storage_2d<rgba16float, write>;
@group(0) @binding(3) var<uniform> bloom: BloomUniform;
@group(0) @binding(4) var bloom_hit: texture_2d<u32>;

// The hit record's flags: a surface hit, or a translucent layer in front of whatever lies
// behind it (hitrec.wgsl's HIT_FOUND and HIT_TRANSLUCENT; this source has no prelude).
const BLOOM_HIT_SURFACE: u32 = 5u;

// The largest value a level holds: rgba16float's finite range, so an inf input cannot poison it.
const BLOOM_MAX: f32 = 60000.0;

fn bloom_luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// `c` through the soft knee: `c` times the knee's curve of its luminance over its luminance.
fn bloom_knee(c: vec3<f32>) -> vec3<f32> {
    let y = bloom_luma(c);
    let s = clamp(y - bloom.threshold + bloom.knee, 0.0, 2.0 * bloom.knee);
    let soft = s * s / max(4.0 * bloom.knee, 1e-6);
    let w = max(soft, y - bloom.threshold);
    if (w <= 0.0 || y <= 0.0) {
        return vec3<f32>(0.0);
    }
    return c * (w / y);
}

// True when the hit record under source texel `q` holds a surface: the record at the internal
// size, the texel scaled down to it by integer division (the identity when FSR 2 is bypassed at
// equal sizes). A miss is sky or the sun's disc, which do not bloom.
fn bloom_surface(q: vec2<i32>, size: vec2<i32>) -> bool {
    let hit_size = vec2<i32>(textureDimensions(bloom_hit));
    let r = clamp((q * hit_size) / size, vec2<i32>(0), hit_size - 1);
    return (textureLoad(bloom_hit, r, 0).w & BLOOM_HIT_SURFACE) != 0u;
}

// Texel `p` of the source, clamped to its edge; through the knee and the surface test in the
// threshold pass.
fn bloom_texel(p: vec2<i32>, knee: bool) -> vec3<f32> {
    let size = vec2<i32>(textureDimensions(bloom_src));
    let q = clamp(p, vec2<i32>(0), size - 1);
    let c = clamp(textureLoad(bloom_src, q, 0).xyz, vec3<f32>(0.0), vec3<f32>(BLOOM_MAX));
    if (knee) {
        if (!bloom_surface(q, size)) {
            return vec3<f32>(0.0);
        }
        return bloom_knee(c);
    }
    return c;
}

// The bilinear sample at the texel corner whose lower-left texel is `p`: the mean of the 2 x 2
// texels from `p`; with `karis`, each texel weighted by 1 / (1 + luma) (Karis's average), so a
// lone bright texel adds about 1 to its tap however bright it is.
fn bloom_corner(p: vec2<i32>, knee: bool, karis: bool) -> vec3<f32> {
    let t0 = bloom_texel(p, knee);
    let t1 = bloom_texel(p + vec2<i32>(1, 0), knee);
    let t2 = bloom_texel(p + vec2<i32>(0, 1), knee);
    let t3 = bloom_texel(p + vec2<i32>(1, 1), knee);
    if (!karis) {
        return 0.25 * (t0 + t1 + t2 + t3);
    }
    let w = 1.0 / (1.0 + vec4<f32>(bloom_luma(t0), bloom_luma(t1), bloom_luma(t2), bloom_luma(t3)));
    return (t0 * w.x + t1 * w.y + t2 * w.z + t3 * w.w) / (w.x + w.y + w.z + w.w);
}

// The 13-tap downsample (Jimenez 2014) of the source for the level texel `o`: its centre lies
// at the source's texel corner 2 o + 1, its taps at the corners 0, +-1 and +-2 texels from it.
// The four inner taps make a group of weight 1/2, the four 2 x 2 squares of the outer nine
// groups of 1/8 each.
fn bloom_13(o: vec2<i32>, knee: bool, karis: bool) -> vec3<f32> {
    // Tap (dx, dy) in -2..2 reads the corner at 2 o + 1 + (dx, dy): its 2 x 2 texels start at
    // 2 o + (dx, dy).
    let b = 2 * o;
    let a = bloom_corner(b + vec2<i32>(-2, -2), knee, karis);
    let bb = bloom_corner(b + vec2<i32>(0, -2), knee, karis);
    let c = bloom_corner(b + vec2<i32>(2, -2), knee, karis);
    let d = bloom_corner(b + vec2<i32>(-1, -1), knee, karis);
    let e = bloom_corner(b + vec2<i32>(1, -1), knee, karis);
    let f = bloom_corner(b + vec2<i32>(-2, 0), knee, karis);
    let g = bloom_corner(b, knee, karis);
    let h = bloom_corner(b + vec2<i32>(2, 0), knee, karis);
    let i = bloom_corner(b + vec2<i32>(-1, 1), knee, karis);
    let j = bloom_corner(b + vec2<i32>(1, 1), knee, karis);
    let k = bloom_corner(b + vec2<i32>(-2, 2), knee, karis);
    let l = bloom_corner(b + vec2<i32>(0, 2), knee, karis);
    let m = bloom_corner(b + vec2<i32>(2, 2), knee, karis);
    return 0.125 * (d + e + i + j)
        + 0.03125 * ((a + bb + f + g) + (bb + c + g + h) + (f + g + k + l) + (g + h + l + m));
}

// The low level's bilinear sample at `u`, in its texel units (texel centres at k + 0.5).
fn bloom_low_at(u: vec2<f32>) -> vec3<f32> {
    let size = vec2<i32>(textureDimensions(bloom_low));
    let q = u - 0.5;
    let f = floor(q);
    let t = q - f;
    let p = vec2<i32>(f);
    let at = bloom_low_quad(p, size);
    let x0 = mix(at[0], at[1], t.x);
    let x1 = mix(at[2], at[3], t.x);
    return mix(x0, x1, t.y);
}

// The low level's 2 x 2 texels from `p`, clamped to its edge.
fn bloom_low_quad(p: vec2<i32>, size: vec2<i32>) -> array<vec3<f32>, 4> {
    let hi = size - 1;
    return array<vec3<f32>, 4>(
        textureLoad(bloom_low, clamp(p, vec2<i32>(0), hi), 0).xyz,
        textureLoad(bloom_low, clamp(p + vec2<i32>(1, 0), vec2<i32>(0), hi), 0).xyz,
        textureLoad(bloom_low, clamp(p + vec2<i32>(0, 1), vec2<i32>(0), hi), 0).xyz,
        textureLoad(bloom_low, clamp(p + vec2<i32>(1, 1), vec2<i32>(0), hi), 0).xyz,
    );
}

// The 3 x 3 tent upsample of the low level for the texel `p` of the level twice its size:
// nine bilinear samples one low texel apart around `p`'s centre, weighted 1, 2, 1 / 2, 4, 2 /
// 1, 2, 1 over 16.
fn bloom_tent(p: vec2<i32>) -> vec3<f32> {
    let u = (vec2<f32>(p) + 0.5) * 0.5;
    var s = 4.0 * bloom_low_at(u);
    s += 2.0 * (bloom_low_at(u + vec2<f32>(1.0, 0.0)) + bloom_low_at(u - vec2<f32>(1.0, 0.0))
        + bloom_low_at(u + vec2<f32>(0.0, 1.0)) + bloom_low_at(u - vec2<f32>(0.0, 1.0)));
    s += bloom_low_at(u + vec2<f32>(1.0, 1.0)) + bloom_low_at(u + vec2<f32>(-1.0, 1.0))
        + bloom_low_at(u + vec2<f32>(1.0, -1.0)) + bloom_low_at(u + vec2<f32>(-1.0, -1.0));
    return s / 16.0;
}

fn bloom_out_of(gid: vec3<u32>) -> bool {
    let size = textureDimensions(bloom_dst);
    return gid.x >= size.x || gid.y >= size.y;
}

@compute @workgroup_size(8, 8, 1)
fn bloom_threshold(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (bloom_out_of(gid)) {
        return;
    }
    let o = vec2<i32>(gid.xy);
    let c = bloom_13(o, true, bloom.karis != 0u);
    textureStore(bloom_dst, o, vec4<f32>(min(c, vec3<f32>(BLOOM_MAX)), 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn bloom_down(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (bloom_out_of(gid)) {
        return;
    }
    let o = vec2<i32>(gid.xy);
    textureStore(bloom_dst, o, vec4<f32>(bloom_13(o, false, false), 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn bloom_up(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (bloom_out_of(gid)) {
        return;
    }
    let p = vec2<i32>(gid.xy);
    let c = textureLoad(bloom_src, p, 0).xyz + bloom_tent(p);
    textureStore(bloom_dst, p, vec4<f32>(min(c, vec3<f32>(BLOOM_MAX)), 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn bloom_add(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (bloom_out_of(gid)) {
        return;
    }
    let p = vec2<i32>(gid.xy);
    let c = textureLoad(bloom_src, p, 0);
    textureStore(bloom_dst, p, vec4<f32>(min(c.xyz + bloom.scale * bloom_tent(p), vec3<f32>(BLOOM_MAX)), c.w));
}
