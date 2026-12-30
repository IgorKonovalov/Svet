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

// Cooperative workgroup tile (Plan 0149 Phase 4, ADR-0088): 20x20 = 400 texels for
// `bloom_threshold` and `bloom_down` (rgb + Karis weight `1 / (1 + luma)` in w), and 8x8 = 64
// low-level texels for `bloom_up` and `bloom_add`, stored in `hf4` (`f16` on `SHADER_F16`
// devices, halving workgroup memory from 6.4 KiB to 3.2 KiB).
var<workgroup> bloom_tile: array<hf4, 400>;

// The bilinear sample at the tile corner whose lower-left tile texel is `t`: weighted before
// summing so four `BLOOM_MAX` (`60000`) texels never overflow `f16` (`65504`).
fn bloom_corner_tile(t: vec2<i32>, karis: bool) -> hf3 {
    let i0 = u32(t.y) * 20u + u32(t.x);
    let i1 = i0 + 1u;
    let i2 = i0 + 20u;
    let i3 = i2 + 1u;
    let t0 = bloom_tile[i0];
    let t1 = bloom_tile[i1];
    let t2 = bloom_tile[i2];
    let t3 = bloom_tile[i3];
    if (!karis) {
        return hf(0.25) * t0.xyz + hf(0.25) * t1.xyz + hf(0.25) * t2.xyz + hf(0.25) * t3.xyz;
    }
    let num = t0.xyz * t0.w + t1.xyz * t1.w + t2.xyz * t2.w + t3.xyz * t3.w;
    let den = max(t0.w + t1.w + t2.w + t3.w, hf(1e-4));
    return num / den;
}

// The 13-tap downsample (Jimenez 2014) over the preloaded 20x20 tile for local thread `lid`:
// output texel `o = wid * 8 + lid` reads corners centered at `b = 2 * o`, which maps to local
// tile base `lb = 2 * lid + 2` (corners spanning `[0, 19]^2`).
fn bloom_13_tile(lid: vec2<u32>, karis: bool) -> hf3 {
    let b = vec2<i32>(lid * 2u) + vec2<i32>(2, 2);
    let a = bloom_corner_tile(b + vec2<i32>(-2, -2), karis);
    let bb = bloom_corner_tile(b + vec2<i32>(0, -2), karis);
    let c = bloom_corner_tile(b + vec2<i32>(2, -2), karis);
    let d = bloom_corner_tile(b + vec2<i32>(-1, -1), karis);
    let e = bloom_corner_tile(b + vec2<i32>(1, -1), karis);
    let f = bloom_corner_tile(b + vec2<i32>(-2, 0), karis);
    let g = bloom_corner_tile(b, karis);
    let h = bloom_corner_tile(b + vec2<i32>(2, 0), karis);
    let i = bloom_corner_tile(b + vec2<i32>(-1, 1), karis);
    let j = bloom_corner_tile(b + vec2<i32>(1, 1), karis);
    let k = bloom_corner_tile(b + vec2<i32>(-2, 2), karis);
    let l = bloom_corner_tile(b + vec2<i32>(0, 2), karis);
    let m = bloom_corner_tile(b + vec2<i32>(2, 2), karis);
    let w1 = hf(0.125);
    let w2 = hf(0.0625);
    let w3 = hf(0.03125);
    return w1 * d + w1 * e + w1 * i + w1 * j
        + w1 * g
        + w2 * bb + w2 * f + w2 * h + w2 * l
        + w3 * a + w3 * c + w3 * k + w3 * m;
}

// The low level's bilinear sample at `u` from the preloaded 8x8 tile anchored at `low_origin`:
// bit-identical to direct clamped `bloom_low` loads.
fn bloom_low_at_tile(u: vec2<f32>, low_origin: vec2<i32>) -> hf3 {
    let q = u - 0.5;
    let f = floor(q);
    let t = hf2(q - f);
    let lp = vec2<i32>(f) - low_origin;
    let i0 = u32(lp.y) * 8u + u32(lp.x);
    let x0 = mix(bloom_tile[i0].xyz, bloom_tile[i0 + 1u].xyz, t.x);
    let x1 = mix(bloom_tile[i0 + 8u].xyz, bloom_tile[i0 + 9u].xyz, t.x);
    return mix(x0, x1, t.y);
}

// The 3 x 3 tent upsample of the low level for texel `p` from the preloaded 8x8 tile:
// weighted per tap before summing so bright texels stay strictly within `f16` range.
fn bloom_tent_tile(p: vec2<i32>, low_origin: vec2<i32>) -> hf3 {
    let u = (vec2<f32>(p) + 0.5) * 0.5;
    var s = hf(0.25) * bloom_low_at_tile(u, low_origin);
    s += hf(0.125) * bloom_low_at_tile(u + vec2<f32>(1.0, 0.0), low_origin)
        + hf(0.125) * bloom_low_at_tile(u - vec2<f32>(1.0, 0.0), low_origin)
        + hf(0.125) * bloom_low_at_tile(u + vec2<f32>(0.0, 1.0), low_origin)
        + hf(0.125) * bloom_low_at_tile(u - vec2<f32>(0.0, 1.0), low_origin);
    s += hf(0.0625) * bloom_low_at_tile(u + vec2<f32>(1.0, 1.0), low_origin)
        + hf(0.0625) * bloom_low_at_tile(u + vec2<f32>(-1.0, 1.0), low_origin)
        + hf(0.0625) * bloom_low_at_tile(u + vec2<f32>(1.0, -1.0), low_origin)
        + hf(0.0625) * bloom_low_at_tile(u + vec2<f32>(-1.0, -1.0), low_origin);
    return s;
}

fn bloom_out_of(gid: vec3<u32>) -> bool {
    let size = textureDimensions(bloom_dst);
    return gid.x >= size.x || gid.y >= size.y;
}

@compute @workgroup_size(8, 8, 1)
fn bloom_threshold(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
    @builtin(workgroup_id) wid: vec3<u32>,
) {
    let origin = vec2<i32>(wid.xy * 16u) - vec2<i32>(2, 2);
    for (var idx = lane; idx < 400u; idx += 64u) {
        let p = origin + vec2<i32>(i32(idx % 20u), i32(idx / 20u));
        let c = bloom_texel(p, true);
        // Scale Karis weight by 16 (exact power of two; cancels in num / den) so w stays strictly
        // normal in f16 (>= 2.6e-4 > 2^-14) even at BLOOM_MAX = 60000 while num <= 887 << 65504.
        bloom_tile[idx] = hf4(vec4<f32>(c, 16.0 / (1.0 + bloom_luma(c))));
    }
    workgroupBarrier();
    if (bloom_out_of(gid)) {
        return;
    }
    let o = vec2<i32>(gid.xy);
    let c = vec3<f32>(bloom_13_tile(lid.xy, bloom.karis != 0u));
    textureStore(bloom_dst, o, vec4<f32>(min(c, vec3<f32>(BLOOM_MAX)), 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn bloom_down(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
    @builtin(workgroup_id) wid: vec3<u32>,
) {
    let origin = vec2<i32>(wid.xy * 16u) - vec2<i32>(2, 2);
    for (var idx = lane; idx < 400u; idx += 64u) {
        let p = origin + vec2<i32>(i32(idx % 20u), i32(idx / 20u));
        bloom_tile[idx] = hf4(vec4<f32>(bloom_texel(p, false), 0.0));
    }
    workgroupBarrier();
    if (bloom_out_of(gid)) {
        return;
    }
    let o = vec2<i32>(gid.xy);
    textureStore(bloom_dst, o, vec4<f32>(vec3<f32>(bloom_13_tile(lid.xy, false)), 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn bloom_up(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(workgroup_id) wid: vec3<u32>,
) {
    let low_origin = vec2<i32>(wid.xy * 4u) - vec2<i32>(2, 2);
    let hi = vec2<i32>(textureDimensions(bloom_low)) - vec2<i32>(1, 1);
    let q = clamp(low_origin + vec2<i32>(lid.xy), vec2<i32>(0, 0), hi);
    bloom_tile[lid.y * 8u + lid.x] = hf4(vec4<f32>(textureLoad(bloom_low, q, 0).xyz, 0.0));
    workgroupBarrier();
    if (bloom_out_of(gid)) {
        return;
    }
    let p = vec2<i32>(gid.xy);
    let c = textureLoad(bloom_src, p, 0).xyz + vec3<f32>(bloom_tent_tile(p, low_origin));
    textureStore(bloom_dst, p, vec4<f32>(min(c, vec3<f32>(BLOOM_MAX)), 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn bloom_add(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(workgroup_id) wid: vec3<u32>,
) {
    let low_origin = vec2<i32>(wid.xy * 4u) - vec2<i32>(2, 2);
    let hi = vec2<i32>(textureDimensions(bloom_low)) - vec2<i32>(1, 1);
    let q = clamp(low_origin + vec2<i32>(lid.xy), vec2<i32>(0, 0), hi);
    bloom_tile[lid.y * 8u + lid.x] = hf4(vec4<f32>(textureLoad(bloom_low, q, 0).xyz, 0.0));
    workgroupBarrier();
    if (bloom_out_of(gid)) {
        return;
    }
    let p = vec2<i32>(gid.xy);
    let c = textureLoad(bloom_src, p, 0);
    textureStore(
        bloom_dst,
        p,
        vec4<f32>(min(c.xyz + bloom.scale * vec3<f32>(bloom_tent_tile(p, low_origin)), vec3<f32>(BLOOM_MAX)), c.w),
    );
}
