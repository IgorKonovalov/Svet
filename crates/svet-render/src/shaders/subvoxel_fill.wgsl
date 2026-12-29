// Toroidal sub-voxel vegetation fill & clear compute pass (`ADR-0129`, `Plan 0127 Phase 1`).
//
// Populates and clears slots in the fixed-budget `<= 26 MiB` sub-voxel pool lazily on the GPU
// when the camera ring shifts by a brick, new full-detail chunks land in the mirror, or edit
// boxes carve/place grass host voxels. Compiled after `common.wgsl`, `mirror.wgsl` and
// `lod_origin_camera.wgsl`.
//
// Bindings, group 2:
//   0  uniform        sv       `SubvoxelUniform`: directory origin, active grain mode, camera
//                              radius, taper constants, slot layout and batch counts
//   1  storage, rw    sv_buf   unified fixed-reservation sub-voxel buffer: 16-word allocator
//                              header, 2,048-word material bitmask, 24,576-word slot free-stack,
//                              64^3 toroidal directory (`SV_DIR_BASE`) and 24 MiB pool
//                              (`SV_POOL_BASE`)
//   2  storage, read  sv_work  packed incremental dirty-brick list (6-bit x/y/z in bits 0..18)

struct SvFillUniform {
    origin_mode: vec4<i32>,
    cam_radius: vec4<f32>,
    taper: vec4<f32>,
    pool_info: vec4<u32>,
    box_min: vec4<i32>,
    cam_brick: vec4<i32>,
};

struct SvBufferRw {
    alloc_cursor: atomic<u32>,
    free_top: atomic<i32>,
    live_slots: atomic<u32>,
    overflow_count: atomic<u32>,
    _pad0: array<u32, 12>,
    mat_mask: array<u32, 2048>,
    free_stack: array<u32, 24576>,
    _pad1: array<u32, 2032>,
    dir: array<atomic<u32>, 262144>,
    pool: array<u32>,
};

@group(2) @binding(0) var<uniform> sv: SvFillUniform;
@group(2) @binding(1) var<storage, read_write> sv_buf: SvBufferRw;
@group(2) @binding(2) var<storage, read> sv_work: array<u32>;

const SV_NO_GRASS: i32 = -2147483647;

fn svf_dir_idx(b: vec3<i32>) -> u32 {
    let x = u32(b.x & 63);
    let y = u32(b.y & 63);
    let z = u32(b.z & 63);
    return x + 64u * (y + 64u * z);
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
    // Scan from top of brick downward to find an exposed grass-host surface with air above it
    // overlapping `[bz_lo, bz_hi)`.
    var best = SvColInfo(SV_NO_GRASS, bz_hi, 0u);
    for (var z = bz_hi - 1; z >= bz_lo - max_h; z--) {
        let m = svf_voxel_mat(vec3<i32>(wx, wy, z));
        if (m == 0u) {
            continue;
        }
        if (svf_is_grass_host(m)) {
            let zb = z + 1;
            if (zb < bz_hi && zb + max_h > bz_lo) {
                // Verify the voxel immediately above the grass host is true air and find ceiling.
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

// Deterministic blade parameters matching `subvoxel/ring.rs::blade_params`.
// Returns `vec3(height, tip_start, lean_dir)` with `height == 0` when no blade sprouts here.
fn svf_blade_params(sx: i32, sy: i32, z_base_vox: i32, sub_per_voxel: i32) -> vec3<i32> {
    let cx = bitcast<u32>(sx >> 3u);
    let cy = bitcast<u32>(sy >> 3u);
    let clump = hash_u32(cx * 0x9E3779B1u ^ cy * 0x85EBCA77u);
    let h = hash_u32(
        bitcast<u32>(sx)
            ^ hash_u32(bitcast<u32>(sy) ^ hash_u32(bitcast<u32>(z_base_vox) ^ 0x517CC1B7u)),
    );
    let thresh = select(68, 104, sub_per_voxel == 2);
    let clump_bias = i32(clump & 63u) - 32;
    if (i32(h & 255u) >= thresh + clump_bias) {
        return vec3<i32>(0, 0, 0);
    }
    let min_h = select(5, 2, sub_per_voxel == 2);
    let span_h = select(10, 5, sub_per_voxel == 2);
    let raw_h = min_h + i32((h >> 8u) % u32(span_h + 1)) + (clump_bias >> 5u);
    let height = clamp(raw_h, 1, i32(SUBVOXEL_MAX_BLADE_VOX) * sub_per_voxel);
    let lean_dir = i32((h >> 16u) & 3u);
    let tip_start = max((height * 2) / 3, 1);
    return vec3<i32>(height, tip_start, lean_dir);
}

fn svf_variant_for_height(h_sub: i32, height: i32) -> u32 {
    if (h_sub * 3 < height) {
        return 1u;
    }
    if (h_sub * 3 < height * 2) {
        return 2u;
    }
    return 3u;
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
    let idx = (w & 63u) + 64u * (((w >> 6u) & 63u) + 64u * ((w >> 12u) & 63u));
    let old = atomicExchange(&sv_buf.dir[idx], 0u);
    if (old != 0u) {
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

fn svf_eval_cell(
    sx: i32,
    sy: i32,
    sz: i32,
    zb_self: i32,
    ceil_self: i32,
    sub_per_voxel: i32,
    b_vox: vec3<i32>,
    bz: i32,
) -> u32 {
    let vz = sz >> select(2u, 1u, sub_per_voxel == 2);
    if (zb_self != SV_NO_GRASS && vz >= zb_self && vz < ceil_self) {
        let h_self = sz - zb_self * sub_per_voxel;
        let bp = svf_blade_params(sx, sy, zb_self, sub_per_voxel);
        if (bp.x > 0 && h_self >= 0 && h_self < bp.y && h_self < bp.x) {
            return svf_variant_for_height(h_self, bp.x);
        }
    }
    // Check 4 cardinal sub-column neighbors for arching upper blade tips.
    let shift = select(2u, 1u, sub_per_voxel == 2);
    for (var d = 0; d < 4; d++) {
        var dx = 0;
        var dy = 0;
        var want_lean = 0;
        switch d {
            case 0: { dx = -1; dy = 0; want_lean = 0; } // neighbor at -x leans +x (dir 0)
            case 1: { dx = 1; dy = 0; want_lean = 1; }  // neighbor at +x leans -x (dir 1)
            case 2: { dx = 0; dy = -1; want_lean = 2; } // neighbor at -y leans +y (dir 2)
            default: { dx = 0; dy = 1; want_lean = 3; }  // neighbor at +y leans -y (dir 3)
        }
        let nsx = sx + dx;
        let nsy = sy + dy;
        let nwx = nsx >> shift;
        let nwy = nsy >> shift;
        let nlx = nwx - b_vox.x;
        let nly = nwy - b_vox.y;
        var nzb = SV_NO_GRASS;
        if (nlx >= 0 && nlx < 8 && nly >= 0 && nly < 8) {
            nzb = wg_zbase[u32(nlx + 8 * nly)];
        } else {
            // Border neighbor falls back to self column height to stay 0-extra-lookup fast.
            nzb = zb_self;
        }
        if (nzb == SV_NO_GRASS) {
            continue;
        }
        let h_nb = sz - nzb * sub_per_voxel;
        if (h_nb < 1 || h_nb >= i32(SUBVOXEL_MAX_BLADE_VOX) * sub_per_voxel) {
            continue;
        }
        let bp = svf_blade_params(nsx, nsy, nzb, sub_per_voxel);
        if (bp.x > 0 && bp.z == want_lean && h_nb >= bp.y && h_nb < bp.x) {
            return svf_variant_for_height(h_nb, bp.x);
        }
    }
    return 0u;
}

// Fills one world brick per workgroup (`8 x 8` threads): fast-rejects bricks without grass-host
// surfaces, allocates a slot only when non-empty, writes packed 2-bit cells + `4^3` macro-mask +
// per-column anchor nibbles, and publishes `slot + 1` in `sv_buf.dir`.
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
        b = sv.origin_mode.xyz + vec3<i32>(i32(w & 63u), i32((w >> 6u) & 63u), i32((w >> 12u) & 63u));
    }

    if (lid == 0u) {
        wg_skip = 1u;
        atomicStore(&wg_any, 0u);
        atomicStore(&wg_host_mat, 0xFFFFu);
        atomicStore(&wg_macro_lo, 0u);
        atomicStore(&wg_macro_hi, 0u);
        wg_slot = 0xFFFFFFFFu;
        if (in_range) {
            let e_cur = svf_brick_entry(b);
            // A uniform solid brick has no air for sub-voxels to occupy.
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
        return;
    }

    let slot_words = sv.pool_info.x;
    let max_slots = sv.pool_info.y;
    let sub_per_voxel = i32(sv.pool_info.z);
    let is_4x = sub_per_voxel == 4;
    let dir_idx = svf_dir_idx(b);

    if (lid == 0u) {
        let existing = atomicLoad(&sv_buf.dir[dir_idx]);
        if (existing != 0u) {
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
    let shift = select(1u, 2u, is_4x);

    if (is_4x) {
        // 4x (2.5 cm, 32^3): 1,024 words of 1-bit occupancy (32 x-cells per word, 16 words/lane)
        // followed by 64 words of 2-bit per-column variant metadata (`32 x 32` columns).
        for (var w_idx = lid; w_idx < 1024u; w_idx += 64u) {
            let cy = w_idx & 31u;
            let cz = w_idx >> 5u;
            let ly = cy >> 2u;
            let lz = cz >> 2u;
            let sz = b_vox.z * 4 + i32(cz);
            let sy = b_vox.y * 4 + i32(cy);
            var bits = 0u;
            var row_macro_bits_lo = 0u;
            var row_macro_bits_hi = 0u;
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
                let val = svf_eval_cell(sx, sy, sz, zb, cz_ceil, 4, b_vox, b.z);
                if (val != 0u) {
                    bits |= 1u << cx;
                    let mx = cx >> 3u;
                    let mb = mx + 4u * (my + 4u * mz);
                    if (mb < 32u) {
                        row_macro_bits_lo |= 1u << mb;
                    } else {
                        row_macro_bits_hi |= 1u << (mb - 32u);
                    }
                }
            }
            sv_buf.pool[payload_base + w_idx] = bits;
            if (row_macro_bits_lo != 0u) {
                atomicOr(&wg_macro_lo, row_macro_bits_lo);
            }
            if (row_macro_bits_hi != 0u) {
                atomicOr(&wg_macro_hi, row_macro_bits_hi);
            }
        }
        // Reserved 64-word 2-bit column variant map (used by Phase 3 wildflowers; zeroed here).
        sv_buf.pool[payload_base + 1024u + lid] = 0u;
    } else {
        // 2x (5 cm, 16^3): 256 words of packed 2-bit cells (16 x-cells per word, 4 words/lane).
        for (var w_idx = lid; w_idx < 256u; w_idx += 64u) {
            let cy = w_idx & 15u;
            let cz = w_idx >> 4u;
            let ly = cy >> shift;
            let lz = cz >> shift;
            let sz = b_vox.z * 2 + i32(cz);
            let sy = b_vox.y * 2 + i32(cy);
            var packed = 0u;
            var row_macro_bits_lo = 0u;
            var row_macro_bits_hi = 0u;
            let mz = cz >> 2u;
            let my = cy >> 2u;
            for (var cx = 0u; cx < 16u; cx++) {
                let lx = cx >> shift;
                let col_idx = lx + 8u * ly;
                if (((wg_air_mask[col_idx] >> lz) & 1u) == 0u) {
                    continue;
                }
                let zb = wg_zbase[col_idx];
                let cz_ceil = wg_ceil[col_idx];
                let sx = b_vox.x * 2 + i32(cx);
                let val = svf_eval_cell(sx, sy, sz, zb, cz_ceil, 2, b_vox, b.z);
                if (val != 0u) {
                    packed |= (val & 3u) << (2u * cx);
                    let mx = cx >> 2u;
                    let mb = mx + 4u * (my + 4u * mz);
                    if (mb < 32u) {
                        row_macro_bits_lo |= 1u << mb;
                    } else {
                        row_macro_bits_hi |= 1u << (mb - 32u);
                    }
                }
            }
            sv_buf.pool[payload_base + w_idx] = packed;
            if (row_macro_bits_lo != 0u) {
                atomicOr(&wg_macro_lo, row_macro_bits_lo);
            }
            if (row_macro_bits_hi != 0u) {
                atomicOr(&wg_macro_hi, row_macro_bits_hi);
            }
        }
    }
    workgroupBarrier();

    if (lid < 8u) {
        // Pack 8 consecutive `(lx, ly)` columns' `z_base_local + 7` into 4-bit nibbles.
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
        let mlo = atomicLoad(&wg_macro_lo);
        let mhi = atomicLoad(&wg_macro_hi);
        sv_buf.pool[slot_base + 0u] = mlo;
        sv_buf.pool[slot_base + 1u] = mhi;
        sv_buf.pool[slot_base + 2u] = atomicLoad(&wg_host_mat);
        sv_buf.pool[slot_base + 3u] = 0u;
        if ((mlo | mhi) != 0u) {
            atomicStore(&sv_buf.dir[dir_idx], slot + 1u);
        } else {
            // Brick had an exposed grass host but zero sprouted cells: release slot cleanly.
            let prev = atomicExchange(&sv_buf.dir[dir_idx], 0u);
            if (prev == 0u) {
                let top = atomicAdd(&sv_buf.free_top, 1);
                if (top >= 0 && u32(top) < SUBVOXEL_FREE_STACK_LEN) {
                    sv_buf.free_stack[u32(top)] = slot;
                }
                atomicSub(&sv_buf.live_slots, 1u);
            }
        }
    }
}
