// The voxels' colour in layers (colour.rs, ADR-0090): functions of the voxel key and the
// material's colour row alone, with no frame index and no random stream, so the pattern is
// fixed in the world. Compiled after common.wgsl (`hash_u32`, `emission_scale`, `params`) and
// before composite.wgsl, which calls `coloured_albedo` at a hit. No bindings of its own: the
// rows are words of group 0's `emission_scale` past its three blocks of EMISSION_ROWS words,
// the prelude's COLOUR_WORDS a material id (`svet_render::MaterialColour::pack`):
//   0      the seed, an integer as f32
//   1      the speckle's amplitude `a` (layer 1)
//   2..16  the later layers' words, unread here

// The first colour word in `emission_scale`; a row is the prelude's COLOUR_WORDS.
const COLOUR_BASE: u32 = 3u * EMISSION_ROWS;

// The colour rows the buffer holds: the highest id set plus one, 0 with none set.
fn colour_rows() -> u32 {
    return (arrayLength(&emission_scale) - COLOUR_BASE) / COLOUR_WORDS;
}

// Word `k` of material `m`'s row; `m` below `colour_rows()`.
fn colour_word(m: u32, k: u32) -> f32 {
    return emission_scale[COLOUR_BASE + m * COLOUR_WORDS + k];
}

// The speckle's shade of voxel `v` under `seed`, 0 to 3: the top two bits of a hash of the
// key's three words and the seed.
fn speckle_index(v: vec3<i32>, seed: u32) -> u32 {
    let k = bitcast<vec3<u32>>(v);
    return hash_u32(seed ^ hash_u32(k.x ^ hash_u32(k.y ^ hash_u32(k.z)))) >> 30u;
}

// The speckle's factor of voxel `v` at amplitude `a`: `1 + a * s`, `s` one of -1, -1/3, 1/3
// and 1 by `speckle_index`.
fn speckle_factor(v: vec3<i32>, seed: u32, a: f32) -> f32 {
    let s = -1.0 + f32(speckle_index(v, seed)) * (2.0 / 3.0);
    return 1.0 + a * s;
}

// Whether material `m`'s albedo takes a layer this frame: a layer's flag set and a row for `m`
// with a non-zero amplitude of that layer.
fn colour_on(m: u32) -> bool {
    return (params.flags & FLAG_COLOUR_SPECKLE) != 0u && m < colour_rows()
        && colour_word(m, 1u) != 0.0;
}

// Material `m`'s albedo `base` at voxel `v` under the layers `colour_on` finds: the speckle's
// factor times it. A caller tests `colour_on` first; with it false the albedo is `base`.
fn coloured_albedo(base: vec3<f32>, m: u32, v: vec3<i32>) -> vec3<f32> {
    return base * speckle_factor(v, u32(colour_word(m, 0u)), colour_word(m, 1u));
}
