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
//   3   storage  store_near_out   rgba32uint, write: the near map's prefiltered store
//   4   storage  store_levels_out rgba32uint array, write: the levels' prefiltered store
//   5   texture  store_kept       rgba32uint: per tile of the batch (16 a row, 32 x 32 texels
//                                 each) its store as last written, for a tile whose `w` is 1
// and of common.wgsl's group 0 also the mirror (1, 2, 3, 7, 8, 9: pool shards, records, table)
// and the materials (4), which the store's normals read.
// Dispatch: (4, 4, tiles) workgroups of 8 x 8 map cells, a tile's 32 x 32 in z's workgroups.
//
// `far_sun_mips` (its own pipeline, after `far_sun` over the same tiles): per level-3 tile the
// store's two mips, each texel the mean of four of the mip below (sun_term.wgsl's `Store`).
// Group 1: 0 sun_tiles; 6 mip_src (the levels' store, sampled); 7, 8 the mips' outputs.
// Dispatch: (2, 2, tiles) workgroups of 8 x 8 mip-1 texels.

@group(1) @binding(0) var<storage, read> sun_tiles: array<vec4<i32>>;

@group(1) @binding(1) var level_terms_out: texture_storage_2d_array<r32uint, write>;

@group(1) @binding(2) var near_term_out: texture_storage_2d<r32uint, write>;

@group(1) @binding(3) var store_near_out: texture_storage_2d<rgba32uint, write>;

@group(1) @binding(4) var store_levels_out: texture_storage_2d_array<rgba32uint, write>;

@group(1) @binding(5) var store_kept: texture_2d<u32>;

@group(1) @binding(6) var mip_src: texture_2d_array<u32>;

@group(1) @binding(7) var mip1_out: texture_storage_2d<rgba32uint, write>;

@group(1) @binding(8) var mip2_out: texture_storage_2d<rgba32uint, write>;

// A clip chunk table entry's uniform solid bit (far_field.wgsl's CLIP_UNIFORM_BIT).
const STORE_CLIP_UNIFORM: u32 = 0x80000000u;

// The wall cells a side's mean samples at most (a guess: a taller wall is flat enough).
const STORE_WALL_SAMPLES: i32 = 8;

// The cells under a layer column's top the up class's surface cell is looked for in.
const STORE_UP_SCAN: i32 = 4;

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

// Whether cell `c` (of a chunk's `8 e` cells an edge, `e` bricks) of the record a chunk table
// entry `t` names is opaque: its brick's entry from `first`, a uniform brick by its translucent
// bit, a Full brick by the cell's opaque bit.
fn record_cell_solid(t: u32, first: u32, e: i32, c: vec3<i32>) -> bool {
    let b = c / 8;
    let entry = chunk_records[(t & RECORD_MASK) * RECORD_WORDS + ENTRY_WORD + first + u32(b.x + e * (b.y + e * b.z))];
    if (entry == 0u) {
        return false;
    }
    if ((entry & FULL_BIT) == 0u) {
        return (entry & TRANSLUCENT_BIT) == 0u;
    }
    let l = c - b * 8;
    let i = u32(l.x + 8 * (l.y + 8 * l.z));
    return ((slot_word(entry & UNIT_MASK, i / 32u) >> (i % 32u)) & 1u) != 0u;
}

// Whether layer cell `q` of `layer` is opaque: a voxel of the near window (a LOD-only chunk by
// its level-1 cell), or a level's cell from its clip chunk's table entry and record (laid out as
// a full chunk's voxels); air outside the windows and for a translucent material.
fn layer_solid(layer: u32, q: vec3<i32>) -> bool {
    let chunk = floor_div(q, 64);
    if (layer == 0u) {
        let w = params.window_size;
        let rel = chunk - params.window_min;
        if (any(rel < vec3<i32>(0)) || any(rel >= w)) {
            return false;
        }
        let wr = ((chunk % w) + w) % w;
        let t = chunk_table[u32(wr.x + w.x * (wr.y + w.y * wr.z))];
        if (t == ABSENT || (t & EMPTY_BIT) != 0u) {
            return false;
        }
        if ((t & LOD_BIT) != 0u) {
            return record_cell_solid(t, 0u, 4, (q - chunk * 64) >> vec3<u32>(1u));
        }
        return record_cell_solid(t, 0u, 8, q - chunk * 64);
    }
    let rel = chunk - clip_min(layer);
    let w = far.window;
    if (any(rel < vec3<i32>(0)) || any(rel >= vec3<i32>(w))) {
        return false;
    }
    let wr = ((chunk % w) + w) % w;
    let t = chunk_table[far.table_base + (layer - 1u) * u32(w * w * w) + u32(wr.x + w * (wr.y + w * wr.z))];
    if (t == ABSENT) {
        return false;
    }
    if ((t & STORE_CLIP_UNIFORM) != 0u) {
        return !is_translucent(t & 0xFFFFu);
    }
    if ((t & EMPTY_BIT) != 0u) {
        return false;
    }
    return record_cell_solid(t, 0u, 8, q - chunk * 64);
}

// Layer cell `q`'s normal by walk.wgsl's 27-count gradient on the layer's own cells: each axis
// the opaque cells of its positive side minus its negative side's over the 26 neighbours,
// negated and normalised; `fallback` where it vanishes.
fn layer_gradient(layer: u32, q: vec3<i32>, fallback: vec3<f32>) -> vec3<f32> {
    var g = vec3<f32>(0.0);
    for (var z = -1; z <= 1; z++) {
        for (var y = -1; y <= 1; y++) {
            for (var x = -1; x <= 1; x++) {
                let o = vec3<i32>(x, y, z);
                if (any(o != vec3<i32>(0)) && layer_solid(layer, q + o)) {
                    g += vec3<f32>(o);
                }
            }
        }
    }
    return normal_from_gradient(g, fallback);
}

// The store's geometry of map cell `c` of `layer` (height `own`, voxels): the up class the mean
// normal of its 2 x 2 layer columns' surface cells (each column's highest opaque cell within
// STORE_UP_SCAN under the map cell's top with air above it); each wall class its drop to that
// side's neighbour's top in layer cells, and the mean normal of the surface cells (opaque, with
// air across the side) of the side's two layer columns at up to STORE_WALL_SAMPLES heights
// spread evenly down the drop, alternating the columns.
fn store_geometry(layer: u32, c: vec2<i32>, own: f32) -> Store {
    var s = store_none();
    s.found = true;
    let zt = (i32(own) - 1) >> layer;
    let base = c * 2;
    var up = vec3<f32>(0.0);
    var n_up = 0.0;
    for (var i = 0; i < 4; i++) {
        let col = base + vec2<i32>(i & 1, i >> 1);
        for (var dz = 0; dz < STORE_UP_SCAN; dz++) {
            let q = vec3<i32>(col, zt - dz);
            if (layer_solid(layer, q)) {
                if (!layer_solid(layer, q + vec3<i32>(0, 0, 1))) {
                    up += layer_gradient(layer, q, vec3<f32>(0.0, 0.0, 1.0));
                    n_up += 1.0;
                }
                break;
            }
        }
    }
    s.up = select(vec3<f32>(0.0, 0.0, 1.0), up / max(n_up, 1.0), n_up > 0.0);
    for (var k = 0; k < 4; k++) {
        let side = STORE_SIDES[k];
        let hn = layer_height(layer, c + side, own);
        let h = i32(floor((own - hn) / f32(1 << layer)));
        if (h <= 0) {
            continue;
        }
        let n = min(h, STORE_WALL_SAMPLES);
        // The side's two layer columns: its first along the side's other axis, then the next.
        let first = base + max(side, vec2<i32>(0));
        let along = vec2<i32>(abs(side.y), abs(side.x));
        let out = vec3<i32>(side, 0);
        let face = vec3<f32>(vec2<f32>(side), 0.0);
        var sum = vec3<f32>(0.0);
        var cnt = 0.0;
        for (var j = 0; j < n; j++) {
            let q = vec3<i32>(first + along * (j & 1), zt - (j * h) / n);
            if (layer_solid(layer, q) && !layer_solid(layer, q + out)) {
                sum += layer_gradient(layer, q, face);
                cnt += 1.0;
            }
        }
        s.area[k] = f32(h);
        s.walls[k] = select(face, sum / max(cnt, 1.0), cnt > 0.0);
    }
    return s;
}

// The store's texel of batch tile `i` at local cell `local` as last written (`store_kept`).
fn store_kept_at(i: u32, local: vec2<i32>) -> Store {
    let at = vec2<i32>(i32(i % 16u), i32(i / 16u)) * COLUMN_CELLS + local;
    return store_unpack(textureLoad(store_kept, at, 0));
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
    // A cell with no top: computed, lit, no wall and the up mean up.
    var st = store_none();
    st.found = true;
    if (own > -1.0e8) {
        if (tile.w == 1) {
            st = store_kept_at(gid.z, local);
        } else {
            st = store_geometry(layer, c, own);
        }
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
        st.frac = vis;
        st.depth = depth;
    }
    let stored = store_pack(st);
    let w = select(vec2<i32>(far.window), params.window_size.xy, layer == 0u);
    let texel = ((tile.yz % w) + w) % w * COLUMN_CELLS + local;
    if (layer == 0u) {
        textureStore(near_term_out, texel, vec4<u32>(packed));
        textureStore(store_near_out, texel, stored);
    } else {
        textureStore(level_terms_out, texel, i32(layer - 1u), vec4<u32>(packed));
        textureStore(store_levels_out, texel, i32(layer - 1u), stored);
    }
}

// The mean of the `n` x `n` level-3 store texels from texel `at` of `mip_src`'s layer 2, each
// wall mean premultiplied by its wall's share above the line (`store_wall_share`, the cell's top
// from `level_columns`): a texel of mip 1 (`n` 2) or mip 2 (`n` 4) over level 3.
fn store_mean(at: vec2<i32>, n: i32) -> Store {
    var m = store_none();
    m.up = vec3<f32>(0.0);
    m.frac = 0.0;
    let cell = 8.0;
    for (var y = 0; y < n; y++) {
        for (var x = 0; x < n; x++) {
            let t = at + vec2<i32>(x, y);
            let s = store_unpack(textureLoad(mip_src, t, 2, 0));
            let top = column_height(textureLoad(level_columns, t, 2, 0).x);
            m.found = m.found || s.found;
            m.frac += s.frac;
            m.up += s.up;
            for (var k = 0; k < 4; k++) {
                m.area[k] += s.area[k];
                m.walls[k] += s.walls[k] * store_wall_share(top, s.area[k], cell, s.depth);
            }
        }
    }
    let inv = 1.0 / f32(n * n);
    m.frac *= inv;
    m.up *= inv;
    m.area *= inv;
    for (var k = 0; k < 4; k++) {
        m.walls[k] *= inv;
    }
    m.depth = TERM_DEPTH_ALL;
    return m;
}

@compute @workgroup_size(8, 8, 1)
fn far_sun_mips(@builtin(global_invocation_id) gid: vec3<u32>) {
    let tile = sun_tiles[gid.z];
    if (tile.x != 3) {
        return;
    }
    let w = vec2<i32>(far.window);
    let t0 = ((tile.yz % w) + w) % w;
    let l1 = vec2<i32>(gid.xy);
    textureStore(mip1_out, t0 * (COLUMN_CELLS / 2) + l1, store_pack(store_mean(t0 * COLUMN_CELLS + l1 * 2, 2)));
    if (all((l1 & vec2<i32>(1)) == vec2<i32>(0))) {
        let l2 = l1 / 2;
        textureStore(mip2_out, t0 * (COLUMN_CELLS / 4) + l2, store_pack(store_mean(t0 * COLUMN_CELLS + l2 * 4, 4)));
    }
}
