// The sun term's pass (ADR-0112): per queued tile of the near column map or a clip level, every
// map cell's term from the column tops: the tops' normal by Sobel over its 3 x 3 map cells, and
// the key light's visibility and lit depth by the column horizon's walk (key_horizon.wgsl) from
// the cell's centre at its top, lifted a map cell and a half voxel as the read at a hit lifts. A
// near cell walks the near map inside the footprint and the levels past it; a level's cell walks
// the levels alone (`key_levels_tan` holding the near footprint's points), so nothing it reads
// follows the near window. The texel's bits are sun_term.wgsl's. Composed after common.wgsl,
// mirror.wgsl, walk.wgsl, hitrec.wgsl, the sky's modules, key_horizon.wgsl and sun_term.wgsl.
//
// Group 0, its own layout (`frame/far_sun.rs`): of common.wgsl's and sky.wgsl's bindings only
//   0   uniform  params         the near window's minimum and size (the rest zero)
//   16  uniform  sky            the key light's direction and disc radius (the rest zero)
//   19  texture  column_map
//   20  uniform  far            the far uniform, the levels placed and the far limit
//   21  texture  level_columns
// Group 1:
//   0   storage  sun_tiles        array<vec4<i32>>: per tile its layer (0 the near map, k level
//                                 k) in x and its column (chunks of that layer) in yz
//   1   storage  level_terms_out  r32uint array, write: common.wgsl's `level_terms`
//   2   storage  near_term_out    r32uint, write: common.wgsl's `near_term`
// Dispatch: (4, 4, tiles) workgroups of 8 x 8 map cells, a tile's 32 x 32 in z's workgroups.

@group(1) @binding(0) var<storage, read> sun_tiles: array<vec4<i32>>;

@group(1) @binding(1) var level_terms_out: texture_storage_2d_array<r32uint, write>;

@group(1) @binding(2) var near_term_out: texture_storage_2d<r32uint, write>;

// Layer `layer`'s height (`column_height`) over its map cell `c` (global map cells of the
// layer); `own` where the layer's window does not hold it or its column holds no top.
fn layer_height(layer: u32, c: vec2<i32>, own: f32) -> f32 {
    var h = -1.0e9;
    if (layer == 0u) {
        let x = c * COLUMN_CELL;
        if (!in_near(x)) {
            return own;
        }
        h = column_height(textureLoad(column_map, near_texel(x), 0).x);
    } else {
        let t = level_texel(layer, c * (COLUMN_CELL << layer));
        if (t.x < 0) {
            return own;
        }
        h = column_height(textureLoad(level_columns, t, i32(layer - 1u), 0).x);
    }
    return select(h, own, h < -1.0e8);
}

// The tops' normal at map cell `c` of `layer` (height `own`, map cells `edge` voxels): the Sobel
// slope over its 3 x 3 cells, an empty neighbour taking `own`.
fn sobel_normal(layer: u32, c: vec2<i32>, own: f32, edge: f32) -> vec3<f32> {
    var g = vec2<f32>(0.0);
    for (var dy = -1; dy <= 1; dy++) {
        for (var dx = -1; dx <= 1; dx++) {
            let w = f32(2 - abs(dx) * abs(dy) - (1 - abs(dx)) * (1 - abs(dy)));
            let h = layer_height(layer, c + vec2<i32>(dx, dy), own);
            g += vec2<f32>(f32(dx) * w, f32(dy) * w) * h;
        }
    }
    return normalize(vec3<f32>(-g / (8.0 * edge), 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn far_sun(@builtin(global_invocation_id) gid: vec3<u32>) {
    let tile = sun_tiles[gid.z];
    let layer = u32(tile.x);
    let local = vec2<i32>(gid.xy);
    let c = tile.yz * COLUMN_CELLS + local;
    let edge = f32(COLUMN_CELL << layer);
    let own = layer_height(layer, c, -1.0e9);
    var packed = term_pack(1.0, TERM_DEPTH_ALL, vec3<f32>(0.0, 0.0, 1.0));
    if (own > -1.0e8) {
        let n = sobel_normal(layer, c, own, edge);
        let lift = edge + 0.5;
        let q = vec3<f32>((vec2<f32>(c) + 0.5) * edge, own + lift);
        let key = key_flat();
        term_note = true;
        term_tan_e = key.z;
        var tan_h = -3.0e38;
        if (layer == 0u) {
            tan_h = max(key_near_tan(q, key.xy), key_levels_tan(q, key.xy, true));
        } else {
            tan_h = key_levels_tan(q, key.xy, false);
        }
        let vis = key_over_wide(tan_h, edge * key.z / max(term_d, edge));
        var depth = TERM_DEPTH_ALL;
        if (term_z > -1.0e37) {
            let cell = f32(1u << layer);
            depth = u32(clamp(floor((q.z - term_z) / cell), 0.0, f32(TERM_DEPTH_ALL)));
        }
        packed = term_pack(vis, depth, n);
    }
    let w = select(vec2<i32>(far.window), params.window_size.xy, layer == 0u);
    let texel = ((tile.yz % w) + w) % w * COLUMN_CELLS + local;
    if (layer == 0u) {
        textureStore(near_term_out, texel, vec4<u32>(packed));
    } else {
        textureStore(level_terms_out, texel, i32(layer - 1u), vec4<u32>(packed));
    }
}
