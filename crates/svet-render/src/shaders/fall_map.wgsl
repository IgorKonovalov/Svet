// Dirty-tile 0.2 m weather FallMap trace, 17x17 morphological closing and scatter
// (`ADR-0031`, `Plan 0036` Phase 2).
//
// Compiled after `common.wgsl`, `mirror.wgsl`, `lod_origin_camera.wgsl`, `walk.wgsl` and
// `weather.wgsl`. Runs with `sentinel` bound at `@group(0) @binding(23)` so the target
// `Rg32Float` map in `@group(2)` never aliases group 0.
//
// Bindings, group 2:
//   0  storage texture (write)  fall_out          active or rebuilding 1024^2 Rg32Float FallMap
//   1  uniform                  fall_tiles        `FallTilesUniform` (origin, slant, <=64 tiles)
//   2  texture_2d<f32>          fall_in           same map read-only for 17x17 closing
//   3  storage (rw)             tile_scratch      64 * 1024 vec2<f32> closed tile buffer
//   4  storage (read)           tile_scratch_in   closed tile buffer read by `fall_map_scatter`

const FALL_RES: i32 = 1024;
const FALL_RES_MASK: i32 = 1023;
const FALL_TILE_EDGE: i32 = 32;
const FALL_VOID_Z: f32 = -1.0e9;

struct FallTiles {
    // [origin_tile_x, origin_tile_y, tile_count, _pad]
    header: vec4<i32>,
    // [slant_x, slant_y, ceiling_z_m, cell_m]
    params: vec4<f32>,
    // Up to 64 (tx, ty) tile coordinates packed two per vec4<i32>.
    tiles: array<vec4<i32>, 32>,
};

@group(2) @binding(0) var fall_out: texture_storage_2d<rg32float, write>;
@group(2) @binding(1) var<uniform> fall_tiles: FallTiles;
@group(2) @binding(2) var fall_in: texture_2d<f32>;
@group(2) @binding(3) var<storage, read_write> tile_scratch: array<vec2<f32>>;
@group(2) @binding(4) var<storage, read> tile_scratch_in: array<vec2<f32>>;

fn fall_tile_coord(slot: u32) -> vec2<i32> {
    let packed = fall_tiles.tiles[slot >> 1u];
    return select(packed.xy, packed.zw, (slot & 1u) != 0u);
}

// Shared memory for exact separable `17 x 17` morphological closing (`erode(dilate(z_top))`)
// over one `8 x 8` sub-tile with a `16`-texel halo (`40 x 40` + `24 x 40` = `10.0 KiB`).
var<workgroup> fm_a: array<f32, 1600>;
var<workgroup> fm_b: array<f32, 960>;

// Pass 2: exact `17 x 17` morphological closing (`max` then `min`) over each dirty tile's `.r`
// channel, writing `(z_top_m, close_z_m)` to `tile_scratch`.
// Dispatch: `[tile_count, 4, 4]` with `@workgroup_size(8, 8, 1)`.
@compute @workgroup_size(8, 8, 1)
fn fall_map_close(
    @builtin(workgroup_id) wid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
    @builtin(local_invocation_index) lane: u32,
) {
    let slot = wid.x;
    if (i32(slot) >= fall_tiles.header.z) {
        return;
    }
    let tile = fall_tile_coord(slot);
    let origin_tex = fall_tiles.header.xy * FALL_TILE_EDGE;
    let max_tex = origin_tex + vec2<i32>(FALL_RES - 1);
    let sub_base = tile * FALL_TILE_EDGE + vec2<i32>(i32(wid.y * 8u), i32(wid.z * 8u));
    let halo_base = sub_base - vec2<i32>(16);

    // 1. Load 40 x 40 input halo (25 loads per thread across 64 lanes).
    for (var i = lane; i < 1600u; i += 64u) {
        let hx = i32(i % 40u);
        let hy = i32(i / 40u);
        let g = clamp(halo_base + vec2<i32>(hx, hy), origin_tex, max_tex);
        let tc = vec2<i32>(g.x & FALL_RES_MASK, g.y & FALL_RES_MASK);
        fm_a[i] = textureLoad(fall_in, tc, 0).r;
    }
    workgroupBarrier();

    // 2. Horizontal dilate (17-wide max): 40 x 40 -> 24 x 40.
    for (var i = lane; i < 960u; i += 64u) {
        let x = i % 24u;
        let y = i / 24u;
        let row = y * 40u + x;
        var mx = fm_a[row];
        for (var dx = 1u; dx < 17u; dx++) {
            mx = max(mx, fm_a[row + dx]);
        }
        fm_b[i] = mx;
    }
    workgroupBarrier();

    // 3. Vertical dilate (17-wide max): 24 x 40 -> 24 x 24.
    for (var i = lane; i < 576u; i += 64u) {
        let x = i % 24u;
        let y = i / 24u;
        var mx = fm_b[y * 24u + x];
        for (var dy = 1u; dy < 17u; dy++) {
            mx = max(mx, fm_b[(y + dy) * 24u + x]);
        }
        fm_a[i] = mx;
    }
    workgroupBarrier();

    // 4. Horizontal erode (17-wide min): 24 x 24 -> 8 x 24.
    for (var i = lane; i < 192u; i += 64u) {
        let x = i % 8u;
        let y = i / 8u;
        let row = y * 24u + x;
        var mn = fm_a[row];
        for (var dx = 1u; dx < 17u; dx++) {
            mn = min(mn, fm_a[row + dx]);
        }
        fm_b[i] = mn;
    }
    workgroupBarrier();

    // 5. Vertical erode (17-wide min): 8 x 24 -> 8 x 8 (one thread per output texel).
    let x = lid.x;
    let y = lid.y;
    var close_z = fm_b[y * 8u + x];
    for (var dy = 1u; dy < 17u; dy++) {
        close_z = min(close_z, fm_b[(y + dy) * 8u + x]);
    }
    let lx = wid.y * 8u + x;
    let ly = wid.z * 8u + y;
    let g = sub_base + vec2<i32>(i32(x), i32(y));
    let tc = vec2<i32>(g.x & FALL_RES_MASK, g.y & FALL_RES_MASK);
    let z_top = textureLoad(fall_in, tc, 0).r;
    if (z_top <= -1.0e8) {
        close_z = z_top;
    } else {
        close_z = max(close_z, z_top);
    }
    tile_scratch[slot * 1024u + ly * 32u + lx] = vec2<f32>(z_top, close_z);
}

// Pass 3: scatter closed `(z_top, close_z)` values back into the dirty tiles of `fall_out`,
// leaving every non-dirty tile bit-identical.
// Dispatch: `[tile_count, 4, 4]` with `@workgroup_size(8, 8, 1)`.
@compute @workgroup_size(8, 8, 1)
fn fall_map_scatter(
    @builtin(workgroup_id) wid: vec3<u32>,
    @builtin(local_invocation_id) lid: vec3<u32>,
) {
    let slot = wid.x;
    if (i32(slot) >= fall_tiles.header.z) {
        return;
    }
    let tile = fall_tile_coord(slot);
    let lx = wid.y * 8u + lid.x;
    let ly = wid.z * 8u + lid.y;
    let gx = tile.x * FALL_TILE_EDGE + i32(lx);
    let gy = tile.y * FALL_TILE_EDGE + i32(ly);
    let tc = vec2<i32>(gx & FALL_RES_MASK, gy & FALL_RES_MASK);
    let v = tile_scratch_in[slot * 1024u + ly * 32u + lx];
    textureStore(fall_out, tc, vec4<f32>(v.x, v.y, 0.0, 0.0));
}
