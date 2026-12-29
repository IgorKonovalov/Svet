// Toroidal sub-voxel vegetation fill & clear compute pass (`ADR-0129`, `Plan 0127`).
//
// Populates and clears slots in the fixed-budget `<= 26 MiB` `2.5 cm` (`4x`, `32^3`/brick)
// sub-voxel pool lazily on the GPU when the camera ring shifts by a brick, new full-detail
// chunks land in the mirror, or edit boxes carve/place grass host voxels. Computes occupancy in
// workgroup shared memory before allocating a slot so empty/bare-ground bricks write
// `SUBVOXEL_DIR_EMPTY` and consume `0` pool slots. Compiled after `common.wgsl`, `mirror.wgsl`
// and `lod_origin_camera.wgsl`.
//
// Bindings, group 2:
//   0  uniform        sv       `SubvoxelUniform`: directory origin, active mode, camera radius,
//                              taper constants, slot layout and batch counts
//   1  storage, rw    sv_buf   unified fixed-reservation sub-voxel buffer: 16-word allocator
//                              header, 2,048-word material bitmask, 6,144-word slot free-stack,
//                              128x128x32 toroidal directory (`SUBVOXEL_DIR_BASE`) and 23 MiB
//                              pool (`SUBVOXEL_POOL_BASE`)
//   2  storage, read  sv_work  packed incremental dirty-brick list (7-bit x, 7-bit y, 5-bit z)

struct SvFillUniform {
    origin_mode: vec4<i32>,
    cam_radius: vec4<f32>,
    taper: vec4<f32>,
    pool_info: vec4<u32>,
    box_min: vec4<i32>,
    cam_brick: vec4<i32>,
    wind_params: vec4<f32>,
    wind_time: vec4<f32>,
    push_origin: vec4<f32>,
};

struct SvBufferRw {
    alloc_cursor: atomic<u32>,
    free_top: atomic<i32>,
    live_slots: atomic<u32>,
    overflow_count: atomic<u32>,
    _pad0: array<u32, 12>,
    mat_mask: array<u32, 2048>,
    free_stack: array<u32, 6144>,
    _pad1: array<u32, 48>,
    dir: array<atomic<u32>, 524288>,
    pool: array<u32>,
};

@group(2) @binding(0) var<uniform> sv: SvFillUniform;
@group(2) @binding(1) var<storage, read_write> sv_buf: SvBufferRw;
@group(2) @binding(2) var<storage, read> sv_work: array<u32>;

const SV_NO_GRASS: i32 = -2147483647;

fn svf_dir_idx(b: vec3<i32>) -> u32 {
    let x = u32(b.x & 127);
    let y = u32(b.y & 127);
    let z = u32(b.z & 31);
    return x + 128u * (y + 128u * z);
}

fn svf_is_grass_host(m: u32) -> bool {
    if (m == 0u || m >= 65536u) {
        return false;
    }
    return ((sv_buf.mat_mask[m >> 5u] >> (m & 31u)) & 1u) != 0u;
}

// Entry of level-0 brick `b` in `chunk_records`, or `0u` when absent, empty or LOD.
fn svf_brick_entry(b: vec3<i32>) -> u32 {
    let chunk = vec3<i32>(b.x >> 3u, b.y >> 3u, b.z >> 3u);
    let t = chunk_table_at(chunk);
    if (t == ABSENT || (t & (EMPTY_BIT | LOD_BIT)) != 0u) {
        return 0u;
    }
    let lb = vec3<u32>(b & vec3<i32>(7));
    return chunk_records[(t & RECORD_MASK) * RECORD_WORDS + ENTRY_WORD + lb.x + 8u * (lb.y + 8u * lb.z)];
}

// Fast palette/uniform check: whether level-0 brick entry `entry` can contain any grass-host voxel.
fn svf_brick_has_host(entry: u32) -> bool {
    if (entry == 0u) {
        return false;
    }
    if ((entry & FULL_BIT) == 0u) {
        if ((entry & TRANSLUCENT_BIT) != 0u) {
            return false;
        }
        return svf_is_grass_host(entry & MATERIAL_MASK);
    }
    let cls = (entry >> CLASS_SHIFT) & 7u;
    if (cls == CLASS_WIDE) {
        return true;
    }
    let slot = shard_index(entry & UNIT_MASK, 0u, params.units_per_shard);
    let n = 1u << class_planes(cls);
    for (var j = 0u; j < (n + 1u) / 2u; j++) {
        let pair = shard_word(slot.x, slot.y + HEADER_WORD + j);
        let a = pair & 0xFFFFu;
        let b = pair >> 16u;
        if (svf_is_grass_host(a) || (2u * j + 1u < n && svf_is_grass_host(b))) {
            return true;
        }
    }
    return false;
}

// Material id at world voxel `v` in level-0 mirror: `0u` for true air, `0xFFFFu` for translucent
// or liquid (never grows grass and blocks blades from growing inside water/glass), or opaque id.
fn svf_voxel_mat(v: vec3<i32>) -> u32 {
    let b = vec3<i32>(v.x >> 3u, v.y >> 3u, v.z >> 3u);
    let entry = svf_brick_entry(b);
    if (entry == 0u) {
        return 0u;
    }
    if ((entry & FULL_BIT) == 0u) {
        if ((entry & TRANSLUCENT_BIT) != 0u) {
            return 0xFFFFu;
        }
        return entry & MATERIAL_MASK;
    }
    let l = vec3<u32>(v & vec3<i32>(7));
    let i = l.x + 8u * (l.y + 8u * l.z);
    let slot = shard_index(entry & UNIT_MASK, 0u, params.units_per_shard);
    let opaque = ((shard_word(slot.x, slot.y + i / 32u) >> (i % 32u)) & 1u) != 0u;
    let cls = (entry >> CLASS_SHIFT) & 7u;
    if (!opaque) {
        if ((entry & TRANSLUCENT_BIT) == 0u) {
            return 0u;
        }
        if (cls == CLASS_WIDE) {
            let word = shard_word(slot.x, slot.y + PAYLOAD_WORD + i / 2u);
            let m = (word >> ((i & 1u) * 16u)) & 0xFFFFu;
            return select(0u, 0xFFFFu, m != 0u);
        }
        let tw = shard_word(slot.x, slot.y + PAYLOAD_WORD + UNIT_WORDS * payload_units(entry) + i / 32u);
        return select(0u, 0xFFFFu, ((tw >> (i % 32u)) & 1u) != 0u);
    }
    if (cls == CLASS_WIDE) {
        let word = shard_word(slot.x, slot.y + PAYLOAD_WORD + i / 2u);
        return (word >> ((i & 1u) * 16u)) & 0xFFFFu;
    }
    var idx = 0u;
    let planes = class_planes(cls);
    for (var k = 0u; k < planes; k++) {
        let w = shard_word(slot.x, slot.y + PAYLOAD_WORD + UNIT_WORDS * k + i / 32u);
        idx |= ((w >> (i % 32u)) & 1u) << k;
    }
    let pair = shard_word(slot.x, slot.y + HEADER_WORD + idx / 2u);
    return (pair >> ((idx & 1u) * 16u)) & 0xFFFFu;
}

struct SvColInfo {
    z_base: i32,
    ceil_z: i32,
    host_mat: u32,
};

// Finds the exposed grass top face `z_base = anchor_z + 1` in world column `(wx, wy)` whose
// blades (up to `SUBVOXEL_MAX_BLADE_VOX` tall) can occupy air voxels inside brick `bz`.
fn svf_find_column(wx: i32, wy: i32, bz: i32) -> SvColInfo {
    let bz_lo = bz * 8;
    let bz_hi = bz_lo + 8;
    let max_h = i32(SUBVOXEL_MAX_BLADE_VOX);
    var best = SvColInfo(SV_NO_GRASS, bz_hi, 0u);
    for (var z = bz_hi - 1; z >= bz_lo - max_h; z--) {
        let m = svf_voxel_mat(vec3<i32>(wx, wy, z));
        if (m == 0u) {
            continue;
        }
        if (svf_is_grass_host(m)) {
            let zb = z + 1;
            if (zb < bz_hi && zb + max_h > bz_lo) {
                if (svf_voxel_mat(vec3<i32>(wx, wy, zb)) == 0u) {
                    var cz = zb + max_h;
                    for (var az = zb + 1; az < zb + max_h; az++) {
                        if (svf_voxel_mat(vec3<i32>(wx, wy, az)) != 0u) {
                            cz = az;
                            break;
                        }
                    }
                    if (cz > bz_lo) {
                        best = SvColInfo(zb, cz, m);
                        break;
                    }
                }
            }
        }
    }
    return best;
}

fn svf_corner_noise(ix: i32, iy: i32, seed: u32) -> f32 {
    let h = hash_u32(
        bitcast<u32>(ix) * 0x9E3779B1u ^ bitcast<u32>(iy) * 0x85EBCA77u ^ seed,
    );
    return f32(h >> 8u) * (1.0 / 16777216.0);
}

// Smooth 2D world-space value noise in `[0, 1]` matching `subvoxel/ring.rs::noise2d`.
fn svf_noise2d(sx: i32, sy: i32, shift: u32, seed: u32) -> f32 {
    let cx = sx >> shift;
    let cy = sy >> shift;
    let mask = (1 << shift) - 1;
    let inv = 1.0 / f32(1u << shift);
    let fx = f32(sx & mask) * inv;
    let fy = f32(sy & mask) * inv;
    let ux = fx * fx * (3.0 - 2.0 * fx);
    let uy = fy * fy * (3.0 - 2.0 * fy);
    let x0 = mix(svf_corner_noise(cx, cy, seed), svf_corner_noise(cx + 1, cy, seed), ux);
    let x1 = mix(svf_corner_noise(cx, cy + 1, seed), svf_corner_noise(cx + 1, cy + 1, seed), ux);
    return mix(x0, x1, uy);
}

// Clumped meadow tuft density matching `subvoxel/ring.rs::tuft_density`.
fn svf_tuft_density(sx: i32, sy: i32) -> f32 {
    let m = svf_noise2d(sx, sy, 7u, 0x2C1B3C6Du);
    let c = svf_noise2d(sx, sy, 5u, 0x517CC1B7u);
    return 0.58 * m + 0.42 * c;
}

// Deterministic `2.5 cm` arched grass blade parameters matching `subvoxel/ring.rs::cpu_blade_params`.
// Returns `vec4(height, tip1, tip2, lean_dir)` with `height == 0` when no blade sprouts here.
fn svf_blade_params(sx: i32, sy: i32, z_base_vox: i32) -> vec4<i32> {
    let d = svf_tuft_density(sx, sy);
    if (d <= 0.605) {
        return vec4<i32>(0);
    }
    let tuft = clamp((d - 0.605) / 0.20, 0.0, 1.0);
    let h = hash_u32(
        bitcast<u32>(sx)
            ^ hash_u32(bitcast<u32>(sy) ^ hash_u32(bitcast<u32>(z_base_vox) ^ 0x517CC1B7u)),
    );
    let thresh = i32(38.0 + 108.0 * tuft);
    if (i32(h & 255u) >= thresh) {
        return vec4<i32>(0);
    }
    let min_h = 10 + i32(tuft * 5.0);
    let span_h = 5 + i32(tuft * 3.0);
    let height = clamp(min_h + i32((h >> 8u) % u32(span_h + 1)), 10, 22);
    let tip1 = max((height * 5) / 10, 1);
    let tip2 = max((height * 8) / 10, tip1 + 1);
    let lean_dir = i32((h >> 16u) & 3u);
    return vec4<i32>(height, tip1, tip2, lean_dir);
}

// Deterministic `8 x 8` sub-voxel (`20 cm`) wildflower cell matching `subvoxel/ring.rs::cpu_flower_cell`.
// Returns `vec3(center_sx, center_sy, height)` with `height == 0` when no flower sprouts in `(fx, fy)`.
fn svf_flower_cell(fx: i32, fy: i32) -> vec3<i32> {
    let cx = fx * 8 + 4;
    let cy = fy * 8 + 4;
    if (svf_tuft_density(cx, cy) <= 0.605) {
        return vec3<i32>(0);
    }
    let fp = svf_noise2d(cx, cy, 7u, 0x7F4A7C15u);
    if (fp <= 0.50) {
        return vec3<i32>(0);
    }
    let fh = hash_u32(
        bitcast<u32>(fx) * 0x9E3779B1u ^ bitcast<u32>(fy) * 0x85EBCA77u ^ 0x3C6EF372u,
    );
    if ((fh & 255u) >= 104u) {
        return vec3<i32>(0);
    }
    let ox = 1 + i32((fh >> 8u) & 3u) + i32((fh >> 10u) & 1u);
    let oy = 1 + i32((fh >> 12u) & 3u) + i32((fh >> 14u) & 1u);
    let height = 13 + i32((fh >> 16u) % 9u);
    return vec3<i32>(fx * 8 + ox, fy * 8 + oy, height);
}

// 2-bit column tag for world sub-column `(sx, sy)`: `0` neutral grass, `1` lush deep grass,
// `2` warm olive grass, `3` wildflower stalk/blossom.
fn svf_column_tag(sx: i32, sy: i32) -> u32 {
    let fl = svf_flower_cell(sx >> 3u, sy >> 3u);
    if (fl.z > 0 && abs(sx - fl.x) + abs(sy - fl.y) <= 1) {
        return 3u;
    }
    let tn = svf_noise2d(sx, sy, 6u, 0xA3C59AC3u);
    let jitter = f32(hash_u32(bitcast<u32>(sx) * 0x7FEB352Du ^ bitcast<u32>(sy) * 0x846CA68Bu) & 31u)
        * (1.0 / 160.0)
        - 0.10;
    let v = tn + jitter;
    if (v < 0.36) {
        return 1u;
    }
    if (v > 0.64) {
        return 2u;
    }
    return 0u;
}

// Clamps `free_top` to `>= 0` before `subvoxel_clear` pushes newly freed slots.
@compute @workgroup_size(1, 1, 1)
fn subvoxel_clamp() {
    let cur = atomicLoad(&sv_buf.free_top);
    if (cur < 0) {
        atomicStore(&sv_buf.free_top, 0);
    }
}

// Clears evicted or edited directory entries and returns any released pool slot to `free_stack`.
@compute @workgroup_size(64, 1, 1)
fn subvoxel_clear(@builtin(global_invocation_id) gid: vec3<u32>) {
    let count = sv.pool_info.w;
    if (gid.x >= count) {
        return;
    }
    let w = sv_work[gid.x];
    let idx = (w & 127u) + 128u * (((w >> 7u) & 127u) + 128u * ((w >> 14u) & 31u));
    let old = atomicExchange(&sv_buf.dir[idx], 0u);
    if (old != 0u && old != SUBVOXEL_DIR_EMPTY) {
        let slot = old - 1u;
        let top = atomicAdd(&sv_buf.free_top, 1);
        if (top >= 0 && u32(top) < SUBVOXEL_FREE_STACK_LEN) {
            sv_buf.free_stack[u32(top)] = slot;
        }
        atomicSub(&sv_buf.live_slots, 1u);
    }
}

var<workgroup> wg_skip: u32;
var<workgroup> wg_any: atomic<u32>;
var<workgroup> wg_slot: u32;
var<workgroup> wg_host_mat: atomic<u32>;
var<workgroup> wg_macro_lo: atomic<u32>;
var<workgroup> wg_macro_hi: atomic<u32>;
var<workgroup> wg_zbase: array<i32, 64>;
var<workgroup> wg_ceil: array<i32, 64>;
var<workgroup> wg_air_mask: array<u32, 64>;
var<workgroup> wg_occ: array<u32, 1024>;

fn svf_neighbor_zbase(nsx: i32, nsy: i32, b_vox: vec3<i32>, zb_self: i32) -> i32 {
    let nlx = (nsx >> 2u) - b_vox.x;
    let nly = (nsy >> 2u) - b_vox.y;
    if (nlx >= 0 && nlx < 8 && nly >= 0 && nly < 8) {
        return wg_zbase[u32(nlx + 8 * nly)];
    }
    return zb_self;
}

fn svf_eval_cell(
    sx: i32,
    sy: i32,
    sz: i32,
    zb_self: i32,
    ceil_self: i32,
    b_vox: vec3<i32>,
) -> bool {
    let vz = sz >> 2u;

    // 1. O(1) wildflower stalk & `+` blossom check in the enclosing `8 x 8` sub-voxel cell.
    let fl = svf_flower_cell(sx >> 3u, sy >> 3u);
    if (fl.z > 0) {
        let manh = abs(sx - fl.x) + abs(sy - fl.y);
        if (manh <= 1) {
            let zb_fl = svf_neighbor_zbase(fl.x, fl.y, b_vox, zb_self);
            if (zb_fl != SV_NO_GRASS && vz >= zb_fl && (zb_self == SV_NO_GRASS || vz < ceil_self)) {
                let h_fl = sz - zb_fl * 4;
                if (manh == 0 && h_fl >= 0 && h_fl < fl.z) {
                    return true;
                }
                if (manh == 1 && (h_fl == fl.z - 1 || h_fl == fl.z - 2)) {
                    return true;
                }
            }
        }
    }

    // 2. Upright grass blade stem at `(sx, sy)`.
    if (zb_self != SV_NO_GRASS && vz >= zb_self && vz < ceil_self) {
        let h_self = sz - zb_self * 4;
        if (h_self >= 0 && h_self < 16) {
            let bp = svf_blade_params(sx, sy, zb_self);
            if (bp.x > 0 && h_self < bp.y) {
                return true;
            }
        }
    }

    // 3. 2-step arched grass fronds leaning 1 or 2 sub-voxels from 4 cardinal neighbors.
    let max_sub = i32(SUBVOXEL_MAX_BLADE_VOX) * 4;
    for (var d = 0; d < 4; d++) {
        var dx = 0;
        var dy = 0;
        var want_lean = 0;
        switch d {
            case 0: { dx = -1; dy = 0; want_lean = 0; }
            case 1: { dx = 1; dy = 0; want_lean = 1; }
            case 2: { dx = 0; dy = -1; want_lean = 2; }
            default: { dx = 0; dy = 1; want_lean = 3; }
        }
        // Step 1: 1 sub-voxel away (`tip1 <= h < tip2`).
        let nsx1 = sx + dx;
        let nsy1 = sy + dy;
        let nzb1 = svf_neighbor_zbase(nsx1, nsy1, b_vox, zb_self);
        if (nzb1 != SV_NO_GRASS) {
            let h1 = sz - nzb1 * 4;
            if (h1 >= 4 && h1 < max_sub) {
                let bp1 = svf_blade_params(nsx1, nsy1, nzb1);
                if (bp1.x > 0 && bp1.w == want_lean && h1 >= bp1.y && h1 < bp1.z) {
                    return true;
                }
            }
        }
        // Step 2: 2 sub-voxels away (`tip2 <= h < height`).
        let nsx2 = sx + 2 * dx;
        let nsy2 = sy + 2 * dy;
        let nzb2 = svf_neighbor_zbase(nsx2, nsy2, b_vox, zb_self);
        if (nzb2 != SV_NO_GRASS) {
            let h2 = sz - nzb2 * 4;
            if (h2 >= 6 && h2 < max_sub) {
                let bp2 = svf_blade_params(nsx2, nsy2, nzb2);
                if (bp2.x > 0 && bp2.w == want_lean && h2 >= bp2.z && h2 < bp2.x) {
                    return true;
                }
            }
        }
    }
    return false;
}

// Fills one world brick per workgroup (`8 x 8` threads): fast-rejects bricks without grass-host
// surfaces, evaluates `32^3` occupancy in shared memory first, writes `SUBVOXEL_DIR_EMPTY` with
// `0` pool slots when empty, and allocates/publishes a `4,400 B` slot only when non-empty.
@compute @workgroup_size(8, 8, 1)
fn subvoxel_fill(
    @builtin(workgroup_id) wgid: vec3<u32>,
    @builtin(local_invocation_id) lid_v: vec3<u32>,
) {
    let lid = lid_v.y * 8u + lid_v.x;
    let list_count = sv.pool_info.w;
    var b = vec3<i32>(0);
    var in_range = true;
    if (list_count == 0u) {
        b = sv.box_min.xyz + vec3<i32>(wgid);
        let d = b - sv.cam_brick.xyz;
        let r = sv.box_min.w;
        in_range = (d.x * d.x + d.y * d.y) <= r * r;
    } else {
        if (wgid.x >= list_count) {
            return;
        }
        let w = sv_work[wgid.x];
        b = sv.origin_mode.xyz
            + vec3<i32>(i32(w & 127u), i32((w >> 7u) & 127u), i32((w >> 14u) & 31u));
    }

    let dir_idx = svf_dir_idx(b);
    if (lid == 0u) {
        wg_skip = 1u;
        atomicStore(&wg_any, 0u);
        atomicStore(&wg_host_mat, 0xFFFFu);
        atomicStore(&wg_macro_lo, 0u);
        atomicStore(&wg_macro_hi, 0u);
        wg_slot = 0xFFFFFFFFu;
        if (in_range) {
            let e_cur = svf_brick_entry(b);
            let cur_uniform_solid = e_cur != 0u && (e_cur & FULL_BIT) == 0u;
            if (!cur_uniform_solid) {
                let e_below = svf_brick_entry(b - vec3<i32>(0, 0, 1));
                if (svf_brick_has_host(e_cur) || svf_brick_has_host(e_below)) {
                    wg_skip = 0u;
                }
            }
        }
    }
    workgroupBarrier();
    if (wg_skip != 0u) {
        if (lid == 0u && in_range) {
            let prev = atomicExchange(&sv_buf.dir[dir_idx], SUBVOXEL_DIR_EMPTY);
            if (prev != 0u && prev != SUBVOXEL_DIR_EMPTY) {
                let top = atomicAdd(&sv_buf.free_top, 1);
                if (top >= 0 && u32(top) < SUBVOXEL_FREE_STACK_LEN) {
                    sv_buf.free_stack[u32(top)] = prev - 1u;
                }
                atomicSub(&sv_buf.live_slots, 1u);
            }
        }
        return;
    }

    let b_vox = b * 8;
    let wx = b_vox.x + i32(lid_v.x);
    let wy = b_vox.y + i32(lid_v.y);
    let col = svf_find_column(wx, wy, b.z);
    wg_zbase[lid] = col.z_base;
    wg_ceil[lid] = col.ceil_z;
    var air_bits = 0u;
    if (col.z_base != SV_NO_GRASS) {
        atomicStore(&wg_any, 1u);
        atomicMin(&wg_host_mat, col.host_mat);
        for (var lz = 0; lz < 8; lz++) {
            if (svf_voxel_mat(vec3<i32>(wx, wy, b_vox.z + lz)) == 0u) {
                air_bits |= 1u << u32(lz);
            }
        }
    }
    wg_air_mask[lid] = air_bits;
    workgroupBarrier();

    if (atomicLoad(&wg_any) == 0u) {
        if (lid == 0u) {
            let prev = atomicExchange(&sv_buf.dir[dir_idx], SUBVOXEL_DIR_EMPTY);
            if (prev != 0u && prev != SUBVOXEL_DIR_EMPTY) {
                let top = atomicAdd(&sv_buf.free_top, 1);
                if (top >= 0 && u32(top) < SUBVOXEL_FREE_STACK_LEN) {
                    sv_buf.free_stack[u32(top)] = prev - 1u;
                }
                atomicSub(&sv_buf.live_slots, 1u);
            }
        }
        return;
    }

    // Evaluate all `32^3` 1-bit cells into shared memory BEFORE touching the pool allocator.
    for (var w_idx = lid; w_idx < 1024u; w_idx += 64u) {
        let cy = w_idx & 31u;
        let cz = w_idx >> 5u;
        let ly = cy >> 2u;
        let lz = cz >> 2u;
        let sz = b_vox.z * 4 + i32(cz);
        let sy = b_vox.y * 4 + i32(cy);
        var bits = 0u;
        var row_macro_lo = 0u;
        var row_macro_hi = 0u;
        let mz = cz >> 3u;
        let my = cy >> 3u;
        for (var cx = 0u; cx < 32u; cx++) {
            let lx = cx >> 2u;
            let col_idx = lx + 8u * ly;
            if (((wg_air_mask[col_idx] >> lz) & 1u) == 0u) {
                continue;
            }
            let zb = wg_zbase[col_idx];
            let cz_ceil = wg_ceil[col_idx];
            let sx = b_vox.x * 4 + i32(cx);
            if (svf_eval_cell(sx, sy, sz, zb, cz_ceil, b_vox)) {
                bits |= 1u << cx;
                let mx = cx >> 3u;
                let mb = mx + 4u * (my + 4u * mz);
                if (mb < 32u) {
                    row_macro_lo |= 1u << mb;
                } else {
                    row_macro_hi |= 1u << (mb - 32u);
                }
            }
        }
        wg_occ[w_idx] = bits;
        if (row_macro_lo != 0u) {
            atomicOr(&wg_macro_lo, row_macro_lo);
        }
        if (row_macro_hi != 0u) {
            atomicOr(&wg_macro_hi, row_macro_hi);
        }
    }
    workgroupBarrier();

    let mlo = atomicLoad(&wg_macro_lo);
    let mhi = atomicLoad(&wg_macro_hi);
    if ((mlo | mhi) == 0u) {
        // Bare-ground gap or empty upper brick: mark non-allocating sentinel (`0` pool slots).
        if (lid == 0u) {
            let prev = atomicExchange(&sv_buf.dir[dir_idx], SUBVOXEL_DIR_EMPTY);
            if (prev != 0u && prev != SUBVOXEL_DIR_EMPTY) {
                let top = atomicAdd(&sv_buf.free_top, 1);
                if (top >= 0 && u32(top) < SUBVOXEL_FREE_STACK_LEN) {
                    sv_buf.free_stack[u32(top)] = prev - 1u;
                }
                atomicSub(&sv_buf.live_slots, 1u);
            }
        }
        return;
    }

    let slot_words = sv.pool_info.x;
    let max_slots = sv.pool_info.y;
    if (lid == 0u) {
        let existing = atomicLoad(&sv_buf.dir[dir_idx]);
        if (existing != 0u && existing != SUBVOXEL_DIR_EMPTY) {
            wg_slot = existing - 1u;
        } else {
            let popped = atomicSub(&sv_buf.free_top, 1);
            var s = 0xFFFFFFFFu;
            if (popped > 0 && u32(popped - 1) < SUBVOXEL_FREE_STACK_LEN) {
                s = sv_buf.free_stack[u32(popped - 1)];
            } else {
                let c = atomicAdd(&sv_buf.alloc_cursor, 1u);
                if (c < max_slots) {
                    s = c;
                }
            }
            if (s < max_slots) {
                atomicAdd(&sv_buf.live_slots, 1u);
                wg_slot = s;
            } else {
                atomicAdd(&sv_buf.overflow_count, 1u);
            }
        }
    }
    workgroupBarrier();

    let slot = wg_slot;
    if (slot == 0xFFFFFFFFu) {
        return;
    }

    let slot_base = slot * slot_words;
    let payload_base = slot_base + SUBVOXEL_SLOT_HEADER_WORDS;
    for (var w_idx = lid; w_idx < 1024u; w_idx += 64u) {
        sv_buf.pool[payload_base + w_idx] = wg_occ[w_idx];
    }

    // Write `64` words of `2`-bit column tags (`16` sub-columns per thread, zero atomics).
    let tag_cy = lid >> 1u;
    let tag_cx0 = (lid & 1u) * 16u;
    let tag_sy = b_vox.y * 4 + i32(tag_cy);
    var col_tags = 0u;
    for (var k = 0u; k < 16u; k++) {
        let tag_sx = b_vox.x * 4 + i32(tag_cx0 + k);
        col_tags |= (svf_column_tag(tag_sx, tag_sy) & 3u) << (2u * k);
    }
    sv_buf.pool[payload_base + 1024u + lid] = col_tags;

    if (lid < 8u) {
        var nibbles = 0u;
        for (var j = 0u; j < 8u; j++) {
            let zb = wg_zbase[lid * 8u + j];
            let enc = select(
                0u,
                u32(clamp(zb - b_vox.z + 7, 0, 15)),
                zb != SV_NO_GRASS,
            );
            nibbles |= enc << (4u * j);
        }
        sv_buf.pool[slot_base + 4u + lid] = nibbles;
    }

    if (lid == 0u) {
        sv_buf.pool[slot_base + 0u] = mlo;
        sv_buf.pool[slot_base + 1u] = mhi;
        sv_buf.pool[slot_base + 2u] = atomicLoad(&wg_host_mat);
        sv_buf.pool[slot_base + 3u] = 0u;
        atomicStore(&sv_buf.dir[dir_idx], slot + 1u);
    }
}
