// One-time seeded GPU 3D cloud noise generator and mip chain builder (`ADR-0030`, `Plan 0187`).
// Compiled after `clouds_common.wgsl`.
// - `cloud_noise_base` (`128^3` `rgba8unorm`, 8 mips): R = Perlin-Worley base shape,
//   G/B/A = 3 tileable Worley FBM octaves (periods 4, 8, 16) for cumulus sculpting.
// - `cloud_noise_detail` (`32^3` `rgba8unorm`, 6 mips): R/G/B = 3 tileable Worley detail
//   octaves (periods 4, 8, 16) for billowy edge erosion, A = fine curl/wisps.
// - `cloud_noise_mip`: 2x2x2 box filter downsampling mip `k` -> `k + 1` on both 3D volumes.
//
// Bindings, group 2:
//   0  storage texture 3d  noise_out    write-only mip 0 target (`rgba8unorm`)
//   1  texture_3d<f32>     mip_src      source mip level for downsampling
//   2  storage texture 3d  mip_dst      destination mip level (`rgba8unorm`)

@group(2) @binding(0) var noise_out: texture_storage_3d<rgba8unorm, write>;
@group(2) @binding(1) var mip_src: texture_3d<f32>;
@group(2) @binding(2) var mip_dst: texture_storage_3d<rgba8unorm, write>;

// Fast single-hash 3D cell jitter: packs three independent 10-bit coordinates in `[0, 1)` from
// one integer mix (1024 sub-cell steps per axis, far finer than 32 texels/cell at period 4).
fn cloud_cell_jitter(c: vec3<u32>, seed: u32) -> vec3<f32> {
    let h = cloud_pcg((c.x * 374761393u) ^ (c.y * 668265263u) ^ (c.z * 2147483647u) ^ seed);
    return vec3<f32>(
        f32(h & 1023u),
        f32((h >> 10u) & 1023u),
        f32((h >> 20u) & 1023u),
    ) * (1.0 / 1024.0);
}

fn cloud_cell_scalar(c: vec3<u32>, seed: u32) -> f32 {
    let h = cloud_pcg((c.x * 374761393u) ^ (c.y * 668265263u) ^ (c.z * 2147483647u) ^ seed);
    return f32(h & 0x00FFFFFFu) * (1.0 / 16777216.0);
}

// Tileable 3D value noise of power-of-two cell period `period` (`mask = period - 1`).
fn cloud_tile_value3d(uvw: vec3<f32>, period: u32, seed: u32) -> f32 {
    let mask = vec3<u32>(period - 1u);
    let p = uvw * f32(period);
    let i0 = vec3<i32>(floor(p));
    let f = p - floor(p);
    let u = f * f * (3.0 - 2.0 * f);
    let b0 = vec3<u32>(i0) & mask;
    let b1 = (b0 + vec3<u32>(1u)) & mask;
    let c000 = cloud_cell_scalar(vec3<u32>(b0.x, b0.y, b0.z), seed);
    let c100 = cloud_cell_scalar(vec3<u32>(b1.x, b0.y, b0.z), seed);
    let c010 = cloud_cell_scalar(vec3<u32>(b0.x, b1.y, b0.z), seed);
    let c110 = cloud_cell_scalar(vec3<u32>(b1.x, b1.y, b0.z), seed);
    let c001 = cloud_cell_scalar(vec3<u32>(b0.x, b0.y, b1.z), seed);
    let c101 = cloud_cell_scalar(vec3<u32>(b1.x, b0.y, b1.z), seed);
    let c011 = cloud_cell_scalar(vec3<u32>(b0.x, b1.y, b1.z), seed);
    let c111 = cloud_cell_scalar(vec3<u32>(b1.x, b1.y, b1.z), seed);
    let x00 = mix(c000, c100, u.x);
    let x10 = mix(c010, c110, u.x);
    let x01 = mix(c001, c101, u.x);
    let x11 = mix(c011, c111, u.x);
    return mix(mix(x00, x10, u.y), mix(x01, x11, u.y), u.z);
}

// Tileable 3D inverted Worley noise (1.0 at feature points, 0.0 at cell walls) of power-of-two
// cell period `period` (`mask = period - 1`). Bitmask wrap + single-hash jitter avoid integer
// division in the 27-cell neighborhood loop.
fn cloud_tile_worley3d(uvw: vec3<f32>, period: u32, seed: u32) -> f32 {
    let mask = period - 1u;
    let p = uvw * f32(period);
    let i0 = vec3<i32>(floor(p));
    let f = p - floor(p);
    var min_d2 = 1.0;
    for (var dz = -1; dz <= 1; dz++) {
        let cz = u32(i0.z + dz) & mask;
        let oz = f32(dz) - f.z;
        for (var dy = -1; dy <= 1; dy++) {
            let cy = u32(i0.y + dy) & mask;
            let oy = f32(dy) - f.y;
            for (var dx = -1; dx <= 1; dx++) {
                let cx = u32(i0.x + dx) & mask;
                let jitter = cloud_cell_jitter(vec3<u32>(cx, cy, cz), seed);
                let diff = vec3<f32>(f32(dx) - f.x, oy, oz) + jitter;
                min_d2 = min(min_d2, dot(diff, diff));
            }
        }
    }
    return clamp(1.0 - sqrt(min_d2), 0.0, 1.0);
}

fn cloud_remap_01(v: f32, lo: f32, hi: f32) -> f32 {
    return clamp((v - lo) / max(hi - lo, 1e-4), 0.0, 1.0);
}

@compute @workgroup_size(4, 4, 4)
fn cloud_noise_base(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(noise_out);
    if (any(gid >= dims)) {
        return;
    }
    let uvw = (vec3<f32>(gid) + 0.5) / vec3<f32>(dims);
    let seed = clouds.info.w;

    // 3-octave tileable smooth base value noise (Perlin-style FBM).
    let p0 = cloud_tile_value3d(uvw, 4u, seed ^ 0x1111u);
    let p1 = cloud_tile_value3d(uvw, 8u, seed ^ 0x2222u);
    let p2 = cloud_tile_value3d(uvw, 16u, seed ^ 0x3333u);
    let perlin = 0.58 * p0 + 0.28 * p1 + 0.14 * p2;

    // 3 tileable Worley octaves; period 4 is shared between Perlin-Worley (R) and G.
    let w0 = cloud_tile_worley3d(uvw, 4u, seed ^ 0x4444u);
    let w1 = cloud_tile_worley3d(uvw, 8u, seed ^ 0x5555u);
    let w2 = cloud_tile_worley3d(uvw, 16u, seed ^ 0x6666u);
    let pw = cloud_remap_01(perlin, 1.0 - w0, 1.0);
    let r = mix(pw, 0.625 * w0 + 0.25 * w1 + 0.125 * w2, 0.35);

    textureStore(noise_out, vec3<i32>(gid), vec4<f32>(r, w0, w1, w2));
}

@compute @workgroup_size(4, 4, 4)
fn cloud_noise_detail(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(noise_out);
    if (any(gid >= dims)) {
        return;
    }
    let uvw = (vec3<f32>(gid) + 0.5) / vec3<f32>(dims);
    let seed = clouds.info.w ^ 0x7777u;

    let w0 = cloud_tile_worley3d(uvw, 4u, seed ^ 0x1234u);
    let w1 = cloud_tile_worley3d(uvw, 8u, seed ^ 0x5678u);
    let w2 = cloud_tile_worley3d(uvw, 16u, seed ^ 0x9ABCu);
    let wisp = 0.65 * cloud_tile_value3d(uvw, 8u, seed ^ 0xDEF0u)
        + 0.35 * cloud_tile_value3d(uvw, 16u, seed ^ 0x3141u);

    textureStore(noise_out, vec3<i32>(gid), vec4<f32>(w0, w1, w2, wisp));
}

@compute @workgroup_size(4, 4, 4)
fn cloud_noise_mip(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dst_dims = textureDimensions(mip_dst);
    if (any(gid >= dst_dims)) {
        return;
    }
    let src_dims = vec3<i32>(textureDimensions(mip_src));
    let base = vec3<i32>(gid) * 2;
    var sum = vec4<f32>(0.0);
    for (var dz = 0; dz < 2; dz++) {
        for (var dy = 0; dy < 2; dy++) {
            for (var dx = 0; dx < 2; dx++) {
                let c = min(base + vec3<i32>(dx, dy, dz), src_dims - vec3<i32>(1));
                sum += textureLoad(mip_src, c, 0);
            }
        }
    }
    textureStore(mip_dst, vec3<i32>(gid), sum * 0.125);
}
