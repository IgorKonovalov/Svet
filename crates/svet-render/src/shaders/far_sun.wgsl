// Static prefiltered far-normal pass (ADR-0122, Plan 0156 Phase 3): per queued clip-level tile
// (`layer` in `1..=3`), computes footprint-filtered geometric normals (up + 4 walls) from the
// clip occupancy mirror (`store_geometry`) and packs them into `rg32uint` (`store_levels_out`).
// Purely geometric and sun-invariant: never reads sky/sun uniforms and never runs on sun turns.
// Composed after common.wgsl, mirror.wgsl, walk.wgsl, hitrec.wgsl and sun_term.wgsl.
//
// Group 0 (`frame/far_sun.rs`):
//   0   uniform  params
//   1, 2, 3, 4, 7, 8, 9  mirror shards, records, table, materials
//   20  uniform  far
//   21  texture  level_columns
// Group 1 (`far_sun`):
//   0   storage  sun_tiles        array<vec4<i32>>: layer (`1..=3`) in x, clip column in yz
//   2   storage  store_levels_out rg32uint array, write: common.wgsl's `level_store`
// Group 1 (`far_sun_mips`):
//   0   storage  sun_tiles
//   6   texture  mip_src          level_store (sampled)
//   7   storage  mip1_out         rg32uint, write: level 3 mip 1
//   8   storage  mip2_out         rg32uint, write: level 3 mip 2

@group(1) @binding(0) var<storage, read> sun_tiles: array<vec4<i32>>;

@group(1) @binding(2) var store_levels_out: texture_storage_2d_array<rg32uint, write>;

@group(1) @binding(6) var mip_src: texture_2d_array<u32>;

@group(1) @binding(7) var mip1_out: texture_storage_2d<rg32uint, write>;

@group(1) @binding(8) var mip2_out: texture_storage_2d<rg32uint, write>;

const STORE_CLIP_UNIFORM: u32 = 0x80000000u;
const STORE_WALL_SAMPLES: i32 = 8;
const STORE_UP_SCAN: i32 = 4;

fn layer_height(layer: u32, c: vec2<i32>, own: f32) -> f32 {
    let t = level_texel(layer, c * (COLUMN_CELL << layer));
    if (t.x < 0) {
        return own;
    }
    let h = column_height(textureLoad(level_columns, t, i32(layer - 1u), 0).x);
    return select(h, own, h < -1.0e8);
}

fn record_cell_solid(t: u32, c: vec3<i32>) -> bool {
    let b = vec3<i32>(c.x >> 3u, c.y >> 3u, c.z >> 3u);
    let entry = chunk_records[(t & RECORD_MASK) * RECORD_WORDS + ENTRY_WORD + u32(b.x + 8 * (b.y + 8 * b.z))];
    if (entry == 0u) {
        return false;
    }
    if ((entry & FULL_BIT) == 0u) {
        return (entry & TRANSLUCENT_BIT) == 0u;
    }
    let l = c - b * 8;
    let i = u32(l.x + 8 * (l.y + 8 * l.z));
    return ((slot_word(entry & UNIT_MASK, i >> 5u) >> (i & 31u)) & 1u) != 0u;
}

fn layer_solid(layer: u32, q: vec3<i32>) -> bool {
    let chunk = floor_div(q, 64);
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
    return record_cell_solid(t, q - chunk * 64);
}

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

fn store_geometry(layer: u32, c: vec2<i32>, own: f32) -> Store {
    var s = store_none();
    s.found = true;
    s.nonempty = true;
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
        let h = i32(floor((own - hn) / f32(1u << layer)));
        if (h <= 0) {
            continue;
        }
        let n = min(h, STORE_WALL_SAMPLES);
        let first = base + max(side, vec2<i32>(0));
        let along = vec2<i32>(abs(side.y), abs(side.x));
        let out = vec3<i32>(side, 0);
        let face = vec3<f32>(vec2<f32>(side), 0.0);
        var sum = vec3<f32>(0.0);
        var cnt = 0.0;
        for (var j = 0; j < n; j++) {
            var q = vec3<i32>(first + along * (j & 1), zt - (j * h) / n);
            if (!(layer_solid(layer, q) && !layer_solid(layer, q + out))) {
                q -= out;
            }
            if (layer_solid(layer, q) && !layer_solid(layer, q + out)) {
                sum += layer_gradient(layer, q, face);
                cnt += 1.0;
            }
        }
        s.area = vec4_set(s.area, u32(k), f32(h));
        s.walls[k] = select(s.up, sum / max(cnt, 1.0), cnt > 0.0);
    }
    return s;
}

@compute @workgroup_size(8, 8, 1)
fn far_sun(@builtin(global_invocation_id) gid: vec3<u32>) {
    let tile = sun_tiles[gid.z];
    let layer = u32(tile.x);
    if (layer == 0u) {
        return;
    }
    let local = vec2<i32>(gid.xy);
    let c = tile.yz * COLUMN_CELLS + local;
    let own = layer_height(layer, c, -1.0e9);
    var st = store_none();
    st.found = true;
    if (own > -1.0e8) {
        st = store_geometry(layer, c, own);
    }
    let w = vec2<i32>(far.window);
    let texel = ((tile.yz % w) + w) % w * COLUMN_CELLS + local;
    textureStore(store_levels_out, texel, i32(layer - 1u), store_pack(st));
}

fn store_mean(at: vec2<i32>, n: i32) -> Store {
    var m = store_none();
    m.up = vec3<f32>(0.0);
    var n_solid = 0.0;
    for (var y = 0; y < n; y++) {
        for (var x = 0; x < n; x++) {
            let t = at + vec2<i32>(x, y);
            let s = store_unpack(textureLoad(mip_src, t, 2, 0).xy);
            m.found = m.found || s.found;
            if (!s.nonempty) {
                continue;
            }
            m.nonempty = true;
            n_solid += 1.0;
            m.up += s.up;
            for (var k = 0; k < 4; k++) {
                m.area = vec4_set(m.area, u32(k), m.area[k] + s.area[k]);
                m.walls[k] += s.walls[k] * max(s.area[k], 0.0);
            }
        }
    }
    let inv = 1.0 / f32(n * n);
    m.up = select(vec3<f32>(0.0, 0.0, 1.0), m.up / max(n_solid, 1.0), n_solid > 0.0);
    m.area *= inv;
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
        let l2 = vec2<i32>(l1.x >> 1u, l1.y >> 1u);
        textureStore(mip2_out, t0 * (COLUMN_CELLS / 4) + l2, store_pack(store_mean(t0 * COLUMN_CELLS + l2 * 4, 4)));
    }
}
