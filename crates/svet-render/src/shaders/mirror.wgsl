// The mirror's layout and stateless world queries (ADR-0002, ADR-0004, ADR-0018, Plan 0143):
// index/class decode, column map reads, LOD level selection, and stateless 27-count gradient
// normals assembled across brick masks (no `var<private>` state). Its word and bit constants are
// the prelude's (frame/compose.rs, from gpu_world/format.rs): the table, record and entry bits,
// a Full entry's first unit and class (UNIT_MASK, CLASS_SHIFT, CLASS_WIDE), the u32 words of a
// pool unit and of a chunk record, the record word where the brick entries start, the slot words
// of the header, its translucent words and the payload, and MaterialFlags' TRANSLUCENT. The
// stateful DDA walk (walk.wgsl) builds on these.

// `a` divided by `b`, rounded toward minus infinity, for `b` a power of two: an arithmetic
// shift right by log2 `b`, exact for every i32.
fn floor_div(a: vec3<i32>, b: i32) -> vec3<i32> {
    return a >> vec3<u32>(countTrailingZeros(u32(b)));
}

// The shard and index of word `word` of the slot whose first unit is `unit`, over shards of
// `units_per_shard` units (a slot's words run on through its units, which lie in one page, so
// in one shard). Division-free via packed `(mult, shift)` in `params.store_size.w`
// (`ShardLayout::shard_magic`, Plan 0149 Phase 3).
fn shard_index(unit: u32, word: u32, units_per_shard: u32) -> vec2<u32> {
    let magic = u32(params.store_size.w);
    let shard = ((unit >> 12u) * (magic & 0xFFFFu)) >> (magic >> 16u);
    return vec2<u32>(shard, (unit - shard * units_per_shard) * UNIT_WORDS + word);
}

// Read word `index` from pool shard `shard`, uncounted.
fn shard_word(shard: u32, index: u32) -> u32 {
    switch shard {
        case 0u: { return brick_pool0[index]; }
        case 1u: { return brick_pool1[index]; }
        case 2u: { return brick_pool2[index]; }
        default: { return brick_pool3[index]; }
    }
}

// Bit planes of a planar class: 0, 1, 2 or 4 for classes 1 to 4.
fn class_planes(cls: u32) -> u32 {
    return select(cls - 1u, 4u, cls == 4u);
}

// Units of a Full entry's payload: its planes, or 16 of raw ids for class Wide.
fn payload_units(entry: u32) -> u32 {
    let cls = (entry >> CLASS_SHIFT) & 7u;
    return select(class_planes(cls), 16u, cls == CLASS_WIDE);
}

// The column map's cell edge in voxels and cells per chunk edge (`gpu_world::COLUMN_*`). Its
// texel for a column with no opaque voxel is i32's minimum, below every point.
const COLUMN_CELL: i32 = 2;
const COLUMN_CELLS: i32 = 32;

// The finest clip level's mip-`mip` column top at world voxel column `x` (`level_columns`), or
// `COLUMN_NONE` (`-2^31`) where no clip level window holds `x` (Plan 0153 Phase 2, Plan 0218
// Phase 4). `mip` is expressed in near `column_map` mip units (`2^(1 + mip)`-voxel cell edge), so
// clip level `k` (`2^(k + 1)`-voxel mip-0 cell edge) clamps to `eff_m = max(mip - k, 0)`. Scalar
// right-shifts keep NVIDIA Vulkan codegen safe.
fn level_column_top_mip(x: vec2<i32>, mip: u32) -> i32 {
    let w = far.window;
    if (far.levels == 0u || w <= 0) {
        return -2147483647 - 1;
    }
    var best = -2147483647 - 1;
    for (var k = 1u; k <= far.levels; k++) {
        let s = 6u + k;
        let chunk = vec2<i32>(x.x >> s, x.y >> s);
        let rel = chunk - clip_min(k).xy;
        if (any(rel < vec2<i32>(0)) || any(rel >= vec2<i32>(w))) {
            continue;
        }
        let eff_m = min(select(0u, mip - k, mip > k), 5u);
        let cells_m = COLUMN_CELLS >> eff_m;
        let tile = wrap_rel2(rel, clip_min_mod(k).xy, vec2<i32>(w));
        let base = vec2<i32>(chunk.x << s, chunk.y << s);
        let cs = k + 1u + eff_m;
        let local = vec2<i32>((x.x - base.x) >> cs, (x.y - base.y) >> cs);
        let top = textureLoad(level_columns, tile * cells_m + local, i32(k - 1u), i32(eff_m)).x;
        best = max(best, top);
        // Stop at level `k` once `top` sits strictly below `k`'s vertical ceiling so flat/moderate
        // terrain pays 1 texture load, while tall alpine walls rising past `L1`'s Z window climb
        // into coarser levels that cover the peak.
        let z_hi = (clip_min(k).z + w) << s;
        if (top != -2147483647 - 1 && top + (1 << s) < z_hi) {
            return best;
        }
    }
    return best;
}

fn level_column_top(x: vec2<i32>) -> i32 {
    return level_column_top_mip(x, 0u);
}

// Conservative mip-5 maximum of `level_columns` across `[q_min, q_max]` for the finest clip
// level `k` whose XY window covers `[q_min, q_max]`, `2147483647` when `[q_min, q_max]`
// straddles a clip-level border (caller falls back to exact mip-0 taps), or `COLUMN_NONE_I`
// when `far.levels == 0u` or outside all clip levels (Plan 0187).
fn level_columns_mip5_max(q_min: vec2<i32>, q_max: vec2<i32>) -> i32 {
    let fw = far.window;
    if (far.levels == 0u || fw <= 0) {
        return COLUMN_NONE_I;
    }
    let fw2 = vec2<i32>(fw);
    for (var k = 1u; k <= far.levels; k++) {
        let s = 6u + k;
        let cmin = clip_min(k).xy;
        let k_lo = vec2<i32>(cmin.x << s, cmin.y << s);
        let k_hi = vec2<i32>((cmin.x + fw) << s, (cmin.y + fw) << s) - vec2<i32>(1);
        if (all(q_min >= k_lo) && all(q_max <= k_hi)) {
            let c_lo = vec2<i32>(q_min.x >> s, q_min.y >> s);
            let c_hi = vec2<i32>(q_max.x >> s, q_max.y >> s);
            let m = clip_min_mod(k).xy;
            var mx = COLUMN_NONE_I;
            for (var cy = c_lo.y; cy <= c_hi.y; cy++) {
                for (var cx = c_lo.x; cx <= c_hi.x; cx++) {
                    let tile = wrap_rel2(vec2<i32>(cx, cy) - cmin, m, fw2);
                    mx = max(mx, textureLoad(level_columns, tile, i32(k - 1u), 5).x);
                }
            }
            return mx;
        }
        if (q_max.x >= k_lo.x && q_min.x <= k_hi.x && q_max.y >= k_lo.y && q_min.y <= k_hi.y) {
            return 2147483647;
        }
    }
    return COLUMN_NONE_I;
}

// Mip-sampled variant of `column_top_if_loaded` for long-range horizon queries (`shade.wgsl`
// underwater distant-valley horizon, Plan 0218 Phase 4): reads mip `mip` (`0..=5`, `2^(1 + mip)`
// voxel cell edge) of near `column_map` inside the mirror window and the scale-matched mip
// `max(mip - k, 0)` of `level_columns` across active clip levels.
fn column_top_if_loaded_mip(xy: vec2<f32>, mip: u32) -> i32 {
    let lo = params.window_min.xy * 64;
    let hi = (params.window_min.xy + params.window_size.xy) * 64 - vec2<i32>(1);
    let raw = vec2<i32>(floor(xy));
    let m = min(mip, 5u);
    let cells_m = COLUMN_CELLS >> m;
    var top = COLUMN_NONE_I;
    if (all(raw >= lo) && all(raw <= hi)) {
        let c = vec2<i32>(raw.x >> 6u, raw.y >> 6u);
        let tile = wrap_rel2(c - params.window_min.xy, window_min_mod().xy, params.window_size.xy);
        let cs = 1u + m;
        let local = vec2<i32>((raw.x - c.x * 64) >> cs, (raw.y - c.y * 64) >> cs);
        top = textureLoad(column_map, tile * cells_m + local, i32(m)).x;
    }
    if (far.levels > 0u) {
        top = max(top, level_column_top_mip(raw, mip));
    }
    return top;
}

// The column map's top at `p`'s voxel column if that column is loaded (max of near `column_map`
// and far `level_columns` inside the mirror window so `r_lod`-clipped `L1+` roofs are preserved
// over near floors, else `level_columns`), or `COLUMN_NONE_I` when unloaded without clamping to
// the near window's edge (Plan 0155, Plan 0187).
fn column_top_if_loaded(p: vec3<f32>) -> i32 {
    return column_top_if_loaded_mip(p.xy, 0u);
}

// The column map's top at `p`'s voxel column: inside the near window takes the max of near
// `column_map` and `level_columns` when clip levels are placed so `r_lod`-clipped far roofs
// stay visible above near floors; outside it reads `level_columns` (Plan 0153 Phase 2,
// Plan 0187), else clamps into the near window's footprint.
fn column_top(p: vec3<f32>) -> i32 {
    let lo = params.window_min.xy * 64;
    let hi = (params.window_min.xy + params.window_size.xy) * 64 - vec2<i32>(1);
    let raw = vec2<i32>(floor(p.xy));
    let in_near = all(raw >= lo) && all(raw <= hi);
    var top = COLUMN_NONE_I;
    if (in_near || far.levels == 0u) {
        let x = clamp(raw, lo, hi);
        let c = vec2<i32>(x.x >> 6u, x.y >> 6u);
        let tile = wrap_rel2(c - params.window_min.xy, window_min_mod().xy, params.window_size.xy);
        let local = (x - c * 64) / COLUMN_CELL;
        top = textureLoad(column_map, tile * COLUMN_CELLS + local, 0).x;
    }
    if (far.levels > 0u) {
        top = max(top, level_column_top(raw));
    }
    return top;
}

// ADR-0070's amendment: a sky ray that ended without a hit at `p` reached the sky iff `p` lies
// above the top of opaque voxels in its column. The window's top face is above every top.
fn above_column(p: vec3<f32>) -> bool {
    return p.z >= f32(column_top(p) + 1);
}

struct Hit {
    found: bool,
    voxel: vec3<i32>,
    axis: i32,
    t: f32,
    material: u32,
};

// Word `word` of the slot whose first unit is `unit` (a slot's words run on through its units,
// which lie in one page, so in one shard), uncounted.
fn slot_word(unit: u32, word: u32) -> u32 {
    let a = shard_index(unit, word, params.units_per_shard);
    return shard_word(a.x, a.y);
}

// The mip level a LOD-only chunk is walked at: forced, or by its squared chunk distance to the
// LOD origin chunk (`lod_origin_chunk`, supplied by `lod_origin_camera.wgsl` or `bake.wgsl`).
fn lod_level(chunk: vec3<i32>) -> u32 {
    if (params.forced_level != 0u) {
        return params.forced_level;
    }
    let d = chunk - lod_origin_chunk();
    let d2 = dot(d, d);
    if (d2 <= params.lod1_r2) {
        return 1u;
    }
    if (d2 <= params.lod2_r2) {
        return 2u;
    }
    return 3u;
}

// The weight of the far normal for a hit at distance `t` voxels in view `v`: 1 where a voxel
// spans at most `far_lo` pixels across the view's width, 0 at `far_hi` and over, a smoothstep
// between; 0 with the knob off.
fn far_normal_weight(v: View, t: f32) -> f32 {
    if (params.far_hi <= params.far_lo) {
        return 0.0;
    }
    let px = f32(v.rect.z) / ((v.tan_left + v.tan_right) * max(t, 1e-3));
    return 1.0 - smoothstep(params.far_lo, params.far_hi, px);
}

// Whether the light pass draws the sky ray at a covered no-record face on a frame whose light
// history holds: bit 2 of `Params::history` (frame encoded with history) and live sky rays not
// hooked off (`LIGHTING_HOOK_SKY_RAYS_OFF`). shade.wgsl's `sky_sample_read` and pair.wgsl's
// `light_history_at` also need this frame's history valid (bit 0); this test does not, so a
// reset frame holds the same faces it holds after.
fn sky_ray_drawn() -> bool {
    return (params.history & 4u) != 0u && (params.lighting & LIGHTING_HOOK_SKY_RAYS_OFF) == 0u;
}

// `-normalize(g)`, or `fallback` when the gradient `g` vanishes.
fn normal_from_gradient(g: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let l2 = dot(g, g);
    if (l2 < 1e-12) {
        return fallback;
    }
    return -g * inverseSqrt(l2);
}

// Sentinel brick states returned by `brick_mask_state` (disjoint from valid 26-bit `UNIT_MASK`
// slot indices): uniform opaque air/translucent/absent, uniform opaque solid, or a LOD chunk.
const BRICK_AIR: u32 = 0xFFFFFFFFu;
const BRICK_SOLID: u32 = 0xFFFFFFFEu;
const BRICK_LOD: u32 = 0xFFFFFFFDu;

// The chunk table word for `chunk`, or ABSENT outside the mirror window.
fn chunk_table_at(chunk: vec3<i32>) -> u32 {
    let rel = chunk - params.window_min;
    let w = params.window_size;
    if (any(rel < vec3<i32>(0)) || any(rel >= w)) {
        return ABSENT;
    }
    let wr = wrap_rel3(rel, window_min_mod(), w);
    return chunk_table[u32(wr.x + w.x * (wr.y + w.y * wr.z))];
}

// The occupancy state of level-0 brick `b` (8-voxel brick coordinates), reusing `(c0, t0)` when
// `b` lies in chunk `c0`: BRICK_AIR, BRICK_SOLID, BRICK_LOD, or a Full brick's pool slot `unit`.
fn brick_mask_state(b: vec3<i32>, c0: vec3<i32>, t0: u32) -> u32 {
    let chunk = floor_div(b, 8);
    var t = t0;
    if (any(chunk != c0)) {
        t = chunk_table_at(chunk);
    }
    if (t == ABSENT || (t & EMPTY_BIT) != 0u) {
        return BRICK_AIR;
    }
    if ((t & LOD_BIT) != 0u) {
        return BRICK_LOD;
    }
    let lb = vec3<u32>(b & vec3<i32>(7));
    let entry = chunk_records[
        (t & RECORD_MASK) * RECORD_WORDS + ENTRY_WORD + lb.x + 8u * (lb.y + 8u * lb.z)
    ];
    if (entry == 0u) {
        return BRICK_AIR;
    }
    if ((entry & FULL_BIT) == 0u) {
        return select(BRICK_SOLID, BRICK_AIR, (entry & TRANSLUCENT_BIT) != 0u);
    }
    return entry & UNIT_MASK;
}

// The 27-count gradient normal from the packed 27-bit neighbourhood mask `m`
// (bit `(dx + 1) + 3 * (dy + 1) + 9 * (dz + 1)`).
fn gradient27_from_mask(m: u32, fallback: vec3<f32>) -> vec3<f32> {
    let gx = i32(countOneBits(m & 0x04924924u)) - i32(countOneBits(m & 0x01249249u));
    let gy = i32(countOneBits(m & 0x070381c0u)) - i32(countOneBits(m & 0x001c0e07u));
    let gz = i32(countOneBits(m & 0x07fc0000u)) - i32(countOneBits(m & 0x000001ffu));
    return normal_from_gradient(vec3<f32>(f32(gx), f32(gy), f32(gz)), fallback);
}

fn is_translucent(m: u32) -> bool {
    return (bitcast<u32>(materials[m * 4u + 1u].w) & MATERIAL_TRANSLUCENT) != 0u;
}

// Whether voxel `v` is solid to the opaque walk, read without the walk's state: a full chunk's
// opaque mask bit or uniform opaque brick, or a LOD chunk's mip cell; air outside the window,
// in an absent/empty chunk, or on a translucent voxel.
fn mirror_solid_at(v: vec3<i32>) -> bool {
    let chunk = floor_div(v, 64);
    let t = chunk_table_at(chunk);
    if (t == ABSENT || (t & EMPTY_BIT) != 0u) {
        return false;
    }
    var level = 0u;
    var first = 0u;
    if ((t & LOD_BIT) != 0u) {
        level = lod_level(chunk);
        first = select(select(72u, 64u, level == 2u), 0u, level == 1u);
    }
    let base = (t & RECORD_MASK) * RECORD_WORDS;
    let e = 8 >> level;
    let c = (v - chunk * 64) >> vec3<u32>(level);
    let b = floor_div(c, 8);
    let entry = chunk_records[base + ENTRY_WORD + first + u32(b.x + e * (b.y + e * b.z))];
    if (entry == 0u) {
        return false;
    }
    if ((entry & FULL_BIT) == 0u) {
        return (entry & TRANSLUCENT_BIT) == 0u;
    }
    let unit = entry & UNIT_MASK;
    let l = vec3<u32>(c - b * 8);
    let i = l.x + 8u * (l.y + 8u * l.z);
    return ((slot_word(unit, i >> 5u) >> (i & 31u)) & 1u) != 0u;
}

// Locates the host solid world voxel anchoring a cosmetic sub-voxel hit `p` (`ADR-0129`,
// `Plan 0127`, `Plan 0174`): checks the hit cell and immediate `-Z` floor first (grass and top
// leaf tufts), then the remaining 5 immediate neighbors (`+-X, +-Y, +Z` for 6-face canopy leaf
// fringes and vine roots), then downward up to `SUBVOXEL_MAX_BLADE_VOX + 1` (tall meadow blades)
// and upward up to `12` voxels (long hanging vines beneath overhangs).
fn subvoxel_host_voxel(p: vec3<f32>) -> vec3<i32> {
    let base = vec3<i32>(floor(p));
    if (mirror_solid_at(base)) {
        return base;
    }
    let down1 = vec3<i32>(base.x, base.y, base.z - 1);
    if (mirror_solid_at(down1)) {
        return down1;
    }
    let up1 = vec3<i32>(base.x, base.y, base.z + 1);
    if (mirror_solid_at(up1)) {
        return up1;
    }
    let xm = vec3<i32>(base.x - 1, base.y, base.z);
    if (mirror_solid_at(xm)) {
        return xm;
    }
    let xp = vec3<i32>(base.x + 1, base.y, base.z);
    if (mirror_solid_at(xp)) {
        return xp;
    }
    let ym = vec3<i32>(base.x, base.y - 1, base.z);
    if (mirror_solid_at(ym)) {
        return ym;
    }
    let yp = vec3<i32>(base.x, base.y + 1, base.z);
    if (mirror_solid_at(yp)) {
        return yp;
    }
    let max_d = i32(SUBVOXEL_MAX_BLADE_VOX) + 1;
    for (var dz = 2; dz <= max_d; dz++) {
        let v = vec3<i32>(base.x, base.y, base.z - dz);
        if (mirror_solid_at(v)) {
            return v;
        }
    }
    for (var uz = 2; uz <= 12; uz++) {
        let v = vec3<i32>(base.x, base.y, base.z + uz);
        if (mirror_solid_at(v)) {
            return v;
        }
    }
    return down1;
}

// The 26-lookup central-difference fallback used when masks/skips are disabled or a touched
// brick lies in a LOD-only chunk.
fn gradient27_lookup(v: vec3<i32>, fallback: vec3<f32>) -> vec3<f32> {
    var g = vec3<f32>(0.0);
    for (var k = 0u; k < 27u; k++) {
        if (k == 13u) {
            continue;
        }
        let o = vec3<i32>(i32(k % 3u) - 1, i32((k / 3u) % 3u) - 1, i32(k / 9u) - 1);
        if (mirror_solid_at(v + o)) {
            g += vec3<f32>(o);
        }
    }
    return normal_from_gradient(g, fallback);
}

// Central differences of occupancy over the 3 x 3 x 3 voxels around the hit voxel: each axis
// sums the nine voxels on its positive face minus the nine on its negative face. With skips and
// masks on, iterates only the 1 to 8 level-0 bricks overlapping `[v - 1, v + 1]` (1 for interior
// local 1..=6, 2 on a brick face, 4 on an edge, 8 on a corner), packs each brick's opaque mask
// bits (or all-0 / all-1 for uniform air / translucent / absent / solid bricks) into a 27-bit
// mask, and counts each face's 9 bits with `countOneBits`; falls back to `gradient27_lookup`
// only when any touched brick belongs to a LOD-only chunk. The sums are small integers in
// -9..=9, exact in `f32`, so both paths give the same normal bit for bit.
fn gradient27_normal(h: Hit, fallback: vec3<f32>) -> vec3<f32> {
    let v = h.voxel;
    let flags = FLAG_SKIPS | FLAG_MASKS;
    if ((params.flags & flags) == flags) {
        let lo = v - vec3<i32>(1);
        let hi = v + vec3<i32>(1);
        let blo = floor_div(lo, 8);
        let bhi = floor_div(hi, 8);
        let c0 = floor_div(v, 64);
        let t0 = chunk_table_at(c0);
        var m = 0u;
        var hit_lod = (t0 != ABSENT && (t0 & LOD_BIT) != 0u);
        let nx_b = u32(bhi.x - blo.x) + 1u;
        let ny_b = u32(bhi.y - blo.y) + 1u;
        let sx = u32(nx_b == 2u);
        let sy = u32(ny_b == 2u);
        let n_bricks = (1u << (sx + sy)) * (u32(bhi.z - blo.z) + 1u);
        for (var bi = 0u; bi < n_bricks && !hit_lod; bi++) {
            let b = vec3<i32>(
                blo.x + i32(bi & sx),
                blo.y + i32((bi >> sx) & sy),
                blo.z + i32(bi >> (sx + sy)),
            );
            let state = brick_mask_state(b, c0, t0);
            if (state == BRICK_LOD) {
                hit_lod = true;
                break;
            }
            if (state == BRICK_AIR) {
                continue;
            }
            let bmin = b * 8;
            let p0 = max(lo, bmin);
            let p1 = min(hi, bmin + 7);
            let lx0 = u32(p0.x - bmin.x);
            let ly0 = u32(p0.y - bmin.y);
            let ly1 = u32(p1.y - bmin.y);
            let xmask = (1u << u32(p1.x - p0.x + 1)) - 1u;
            let xy_shift = u32(p0.x - lo.x) + 3u * u32(p0.y - lo.y);
            var slot = vec2<u32>(0u);
            if (state != BRICK_SOLID) {
                slot = shard_index(state, 0u, params.units_per_shard);
            }
            for (var z = p0.z; z <= p1.z; z++) {
                let lz = u32(z - bmin.z);
                var w0 = 0xFFFFFFFFu;
                var w1 = 0xFFFFFFFFu;
                if (state != BRICK_SOLID) {
                    if (ly0 < 4u) {
                        w0 = shard_word(slot.x, slot.y + 2u * lz);
                    }
                    if (ly1 >= 4u) {
                        w1 = shard_word(slot.x, slot.y + 2u * lz + 1u);
                    }
                }
                var w24: u32;
                if (ly1 < 4u) {
                    w24 = w0 >> (8u * ly0);
                } else if (ly0 >= 4u) {
                    w24 = w1 >> (8u * (ly0 - 4u));
                } else {
                    let sh = 8u * ly0;
                    w24 = (w0 >> sh) | (w1 << (32u - sh));
                }
                let s = w24 >> lx0;
                let r0 = s & xmask;
                let r1 = select(0u, (s >> 8u) & xmask, ly0 + 1u <= ly1);
                let r2 = select(0u, (s >> 16u) & xmask, ly0 + 2u <= ly1);
                let slice9 = (r0 | (r1 << 3u) | (r2 << 6u)) << xy_shift;
                m |= slice9 << (9u * u32(z - lo.z));
            }
        }
        if (!hit_lod) {
            return gradient27_from_mask(m, fallback);
        }
    }
    return gradient27_lookup(v, fallback);
}
