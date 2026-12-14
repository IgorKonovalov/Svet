// The surface cells' read in the hit pass (ADR-0114): the mean normal about a window hit from
// the eight cells around it, trilinear, each cell's mean kept at its length. Joined after
// walk.wgsl (`descend`, `pool_word`) and hitrec.wgsl (`octa_unfold`); surface_bake.wgsl writes
// the tiles and documents a cell's 16 bits.
//
// Bindings, group 1 (the hit pass's):
//   9  sampled texture  surface_cells   rgba16uint, an array: a tile is 4 x 4 texels, the texel
//                                       (cy, cz) holding cells cx 0..3 in its channels; a 1 x 1
//                                       texel of one layer where the mirror holds no store

@group(1) @binding(9) var surface_cells: texture_2d_array<u32>;

// The tile of the brick holding voxel `v`, plus one; 0 where the brick holds none: not a Full
// brick at level 0, no tile given, or its tile not yet written (the index word is set in the
// frame its tile is baked).
fn surface_tile_of(v: vec3<i32>) -> u32 {
    let dsc = descend(v);
    if (dsc.size != 0 || dsc.level != 0u || (dsc.entry & FULL_BIT) == 0u) {
        return 0u;
    }
    return pool_word(dsc.entry & UNIT_MASK, SURFACE_INDEX_WORD);
}

// Cell `code`'s mean normal at its length (in fifteenths over 15) in xyz, and 1 in w; 0 for a
// cell with no surface voxel.
fn surface_cell_mean(code: u32) -> vec4<f32> {
    let len = code >> 12u;
    if (len == 0u) {
        return vec4<f32>(0.0);
    }
    let q = vec2<i32>(i32(code << 26u) >> 26u, i32(code << 20u) >> 26u);
    return vec4<f32>(octa_unfold(vec2<f32>(q) / 31.0) * (f32(len) / 15.0), 1.0);
}

// The cells' normal at `q`, a point inside the hit voxel: over the eight cells whose centres
// surround it, the trilinear weights renormalised over the cells that hold a surface voxel,
// the weighted mean of their means; xyz its direction, w its length. w is -1 where the hit
// voxel's own brick holds no written tile, 0 where no cell answers or the mean vanishes.
fn surface_cells_normal(q: vec3<f32>) -> vec4<f32> {
    // A brick is eight voxels and four cells to an edge.
    var brick = vec3<i32>(floor(q)) >> vec3<u32>(3u);
    var tile = surface_tile_of(brick * 8);
    if (tile == 0u) {
        return vec4<f32>(0.0, 0.0, 0.0, -1.0);
    }
    // Cell c spans voxels 2c and 2c + 1; its centre is at 2c + 1.
    let s = (q - 1.0) * 0.5;
    let base = vec3<i32>(floor(s));
    let f = s - floor(s);
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    for (var i = 0; i < 8; i++) {
        let o = vec3<i32>(i & 1, (i >> 1) & 1, i >> 2);
        let c = base + o;
        let b = c >> vec3<u32>(2u);
        if (any(b != brick)) {
            brick = b;
            tile = surface_tile_of(b * 8);
        }
        if (tile == 0u) {
            continue;
        }
        let at = tile - 1u;
        let r = at % SURFACE_LAYER_TILES;
        let l = vec3<u32>(c & vec3<i32>(3));
        let texel = vec2<u32>(r % SURFACE_TILES_ROW, r / SURFACE_TILES_ROW) * 4u + l.yz;
        let m = surface_cell_mean(textureLoad(surface_cells, texel, at / SURFACE_LAYER_TILES, 0)[l.x]);
        let w3 = select(1.0 - f, f, o == vec3<i32>(1));
        let w = w3.x * w3.y * w3.z * m.w;
        sum += m.xyz * w;
        weight += w;
    }
    let len = length(sum);
    if (weight <= 0.0 || len < 1e-6) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(sum / len, len / weight);
}
