// The surface cells' bake (ADR-0114): `surface_bake` writes one tile a workgroup, the mean
// normal of each 2 x 2 x 2 cell of a brick over the cell's surface voxels with the mean's
// length kept; `surface_index` sets or clears the bricks' index words in the pool. Joined
// after walk.wgsl, whose `gradient27_normal` gives each surface voxel's normal: the walk runs
// with no skips or masks and a LOD-only chunk at level 1 (the pass's own parameters).
//
// Bindings, `surface_bake` (group 0 is the walk's: the parameters at 0, the pool shards at 1,
// 7, 8 and 9, the records at 2, the chunk table at 3, the material rows at 4, the material
// styles at 11):
//   group 1, binding 0  the jobs, read: per tile the brick's first voxel (xyz) and the tile (w)
//   group 1, binding 1  the store, write: rgba16uint, an array; a tile is 4 x 4 texels, the
//                       texel (cy, cz) holding cells cx 0..3 in its channels
// Bindings, `surface_index` (group 0 holds the parameters alone):
//   group 1, binding 2..5  the pool shards, read and written
//   group 1, binding 6     the index jobs, read: the slot's first unit (x) and the word's value (y)
//
// A cell's 16 bits: the mean normal's octahedral code in bits 0..6 and 6..12 (two's
// complement, -31..=31 over 31), round(15 * the mean's length) in bits 12..16, at least 1 with
// a surface voxel; 0 with none. A surface voxel is a solid voxel with a face neighbour that is
// not solid.

@group(1) @binding(0) var<storage, read> surface_jobs: array<vec4<i32>>;
@group(1) @binding(1) var surface_out: texture_storage_2d_array<rgba16uint, write>;
@group(1) @binding(2) var<storage, read_write> surface_pool0: array<u32>;
@group(1) @binding(3) var<storage, read_write> surface_pool1: array<u32>;
@group(1) @binding(4) var<storage, read_write> surface_pool2: array<u32>;
@group(1) @binding(5) var<storage, read_write> surface_pool3: array<u32>;
@group(1) @binding(6) var<storage, read> surface_index_jobs: array<vec2<u32>>;

// Tiles in a row of a layer and in a layer (`gpu_world::surface`'s TILES_ROW, LAYER_TILES).
const SURFACE_TILES_ROW: u32 = 512u;
const SURFACE_LAYER_TILES: u32 = 262144u;

// The 12 bits of unit normal `n`'s octahedral code.
fn surface_octa(n: vec3<f32>) -> u32 {
    let s = abs(n.x) + abs(n.y) + abs(n.z);
    var o = n.xy / s;
    if (n.z < 0.0) {
        let f = (vec2<f32>(1.0) - abs(o.yx));
        o = vec2<f32>(select(-f.x, f.x, o.x >= 0.0), select(-f.y, f.y, o.y >= 0.0));
    }
    let q = vec2<i32>(round(clamp(o, vec2<f32>(-1.0), vec2<f32>(1.0)) * 31.0));
    return (u32(q.x) & 63u) | ((u32(q.y) & 63u) << 6u);
}

// The cell whose first voxel is `base`.
fn surface_cell(base: vec3<i32>) -> u32 {
    var sum = vec3<f32>(0.0);
    var count = 0.0;
    for (var i = 0; i < 8; i++) {
        let v = base + vec3<i32>(i & 1, (i >> 1) & 1, i >> 2);
        if (!solid_at(v)) {
            continue;
        }
        let buried = solid_at(v + vec3<i32>(1, 0, 0)) && solid_at(v - vec3<i32>(1, 0, 0))
            && solid_at(v + vec3<i32>(0, 1, 0)) && solid_at(v - vec3<i32>(0, 1, 0))
            && solid_at(v + vec3<i32>(0, 0, 1)) && solid_at(v - vec3<i32>(0, 0, 1));
        if (buried) {
            continue;
        }
        sum += gradient27_normal(Hit(true, v, 0, 0.0, 0u), vec3<f32>(0.0));
        count += 1.0;
    }
    if (count == 0.0) {
        return 0u;
    }
    let mean = sum / count;
    let len = length(mean);
    let q = u32(clamp(round(15.0 * len), 1.0, 15.0));
    var code = 0u;
    if (len > 1e-6) {
        code = surface_octa(mean / len);
    }
    return code | (q << 12u);
}

@compute @workgroup_size(4, 4, 1)
fn surface_bake(
    @builtin(workgroup_id) group: vec3<u32>,
    @builtin(local_invocation_id) at: vec3<u32>,
) {
    let job = surface_jobs[group.x];
    let tile = u32(job.w);
    let row = job.xyz + 2 * vec3<i32>(0, i32(at.x), i32(at.y));
    let cells = vec4<u32>(
        surface_cell(row),
        surface_cell(row + vec3<i32>(2, 0, 0)),
        surface_cell(row + vec3<i32>(4, 0, 0)),
        surface_cell(row + vec3<i32>(6, 0, 0)),
    );
    let r = tile % SURFACE_LAYER_TILES;
    let texel = vec2<u32>(r % SURFACE_TILES_ROW, r / SURFACE_TILES_ROW) * 4u + at.xy;
    textureStore(surface_out, texel, tile / SURFACE_LAYER_TILES, cells);
}

@compute @workgroup_size(64)
fn surface_index(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= arrayLength(&surface_index_jobs)) {
        return;
    }
    let job = surface_index_jobs[id.x];
    // A job past the batch names no unit.
    if (job.x == 0xFFFFFFFFu) {
        return;
    }
    let at = shard_index(job.x, SURFACE_INDEX_WORD, params.units_per_shard);
    switch (at.x) {
        case 0u: { surface_pool0[at.y] = job.y; }
        case 1u: { surface_pool1[at.y] = job.y; }
        case 2u: { surface_pool2[at.y] = job.y; }
        default: { surface_pool3[at.y] = job.y; }
    }
}
