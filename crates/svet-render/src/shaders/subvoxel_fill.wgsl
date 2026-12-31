// Toroidal sub-voxel vegetation fill & clear compute pass (`ADR-0129`, `Plan 0127`, `Plan 0174`).
//
// Populates and clears slots in the fixed-budget `<= 26 MiB` `2.5 cm` (`4x`, `32^3`/brick)
// sub-voxel pool lazily on the GPU when the camera ring shifts by a brick, new full-detail
// chunks land in the mirror, edit boxes carve/place host voxels, or vegetation settings change:
//   - Top-face meadow grass & wildflowers (`Plan 0127`, `R = 32 m`)
//   - Downward hanging vine/moss & weeping willow strands under overhangs (`R_vine = 19 m`)
//   - Opt-in still 6-face 3D canopy leaf fringes: broadleaf clusters, conifer needle sprays,
//     willow droops (`Plan 0174`, spherical `R_foliage = 15 m`)
// Computes occupancy in workgroup shared memory before allocating a slot so empty bricks write
// `SUBVOXEL_DIR_EMPTY` and consume `0` pool slots. Compiled after `common.wgsl`, `mirror.wgsl`
// and `lod_origin_camera.wgsl`.
//
// Bindings, group 2:
//   0  uniform        sv       `SubvoxelUniform`: directory origin, active mode bitmask, camera
//                              eye + radii, taper constants, slot layout and batch counts
//   1  storage, rw    sv_buf   unified fixed-reservation sub-voxel buffer: 16-word allocator
//                              header, 2,048-word 4-bit material role table (`16,384` ids),
//                              6,144-word slot free-stack, 128x128x32 toroidal directory
//                              (`SUBVOXEL_DIR_BASE`) and 23.625 MiB pool (`SUBVOXEL_POOL_BASE`)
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
const SV_NO_VINE: i32 = -2147483647;
const SVF_MAX_VINE_VOX: i32 = 10;

// Per-material 4-bit role nibble layout (matches `subvoxel/mod.rs::SV_ROLE_*`):
//   bit 0 (1): grass top-face host
//   bits 1..2: leaf style (1 = broad, 2 = needle, 3 = willow)
//   bit 3 (8): overhang vine/moss host
fn svf_mat_roles(m: u32) -> u32 {
    if (m == 0u || m >= 16384u) {
        return 0u;
    }
    return (sv_buf.mat_mask[m >> 3u] >> ((m & 7u) * 4u)) & 15u;
}

fn svf_is_grass_host(m: u32) -> bool {
    return (svf_mat_roles(m) & 1u) != 0u;
}

fn svf_leaf_kind(m: u32) -> u32 {
    return (svf_mat_roles(m) >> 1u) & 3u;
}

fn svf_is_vine_host(m: u32) -> bool {
    let r = svf_mat_roles(m);
    return (r & 8u) != 0u || ((r >> 1u) & 3u) == 3u;
}

fn svf_is_slot(entry: u32) -> bool {
    return entry != 0u && entry != SUBVOXEL_DIR_EMPTY && (entry - 1u) < sv.pool_info.y;
}

fn svf_dir_idx(b: vec3<i32>) -> u32 {
    let x = u32(b.x & 127);
    let y = u32(b.y & 127);
    let z = u32(b.z & 31);
    return x + 128u * (y + 128u * z);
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

// Union of 4-bit role nibbles present in level-0 brick `entry` (bits 0..3; bit 4 set when any
// willow row or vine-host row is present; `0x1Fu` conservatively for `CLASS_WIDE`).
fn svf_brick_roles(entry: u32) -> u32 {
    if (entry == 0u) {
        return 0u;
    }
    if ((entry & FULL_BIT) == 0u) {
        if ((entry & TRANSLUCENT_BIT) != 0u) {
            return 0u;
        }
        let r = svf_mat_roles(entry & MATERIAL_MASK);
        let willow = select(0u, 16u, ((r >> 1u) & 3u) == 3u || (r & 8u) != 0u);
        return r | willow;
    }
    let cls = (entry >> CLASS_SHIFT) & 7u;
    if (cls == CLASS_WIDE) {
        return 0x1Fu;
    }
    let slot = shard_index(entry & UNIT_MASK, 0u, params.units_per_shard);
    let n = 1u << class_planes(cls);
    var mask = 0u;
    for (var j = 0u; j < (n + 1u) / 2u; j++) {
        let pair = shard_word(slot.x, slot.y + HEADER_WORD + j);
        let ra = svf_mat_roles(pair & 0xFFFFu);
        mask |= ra | select(0u, 16u, ((ra >> 1u) & 3u) == 3u || (ra & 8u) != 0u);
        if (2u * j + 1u < n) {
            let rb = svf_mat_roles(pair >> 16u);
            mask |= rb | select(0u, 16u, ((rb >> 1u) & 3u) == 3u || (rb & 8u) != 0u);
        }
    }
    return mask;
}

// Material id at world voxel `v` in level-0 mirror: `0u` for true air, `0xFFFFu` for translucent
// or liquid (never hosts sub-voxels and blocks vegetation inside water/glass), or opaque id.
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

struct SvVineInfo {
    z_anchor: i32,
    max_drop_sub: i32,
    is_willow: u32,
    anchor_mat: u32,
};

// Scans upward from brick `bz` in column `(wx, wy)` for an exposed overhang vine/moss or willow
// underside anchor with at least 3 air voxels of clear vertical drop below it.
fn svf_find_vine_column(wx: i32, wy: i32, bz: i32) -> SvVineInfo {
    let bz_lo = bz * 8;
    let bz_hi = bz_lo + 8;
    var best = SvVineInfo(SV_NO_VINE, 0, 0u, 0u);
    for (var za = bz_lo + 1; za <= bz_hi - 1 + SVF_MAX_VINE_VOX; za++) {
        let m = svf_voxel_mat(vec3<i32>(wx, wy, za));
        if (m == 0u || m == 0xFFFFu) {
            continue;
        }
        let roles = svf_mat_roles(m);
        let is_willow = ((roles >> 1u) & 3u) == 3u;
        let is_vine = (roles & 8u) != 0u;
        if (!is_willow && !is_vine) {
            continue;
        }
        if (svf_voxel_mat(vec3<i32>(wx, wy, za - 1)) != 0u
            || svf_voxel_mat(vec3<i32>(wx, wy, za - 2)) != 0u
            || svf_voxel_mat(vec3<i32>(wx, wy, za - 3)) != 0u) {
            continue;
        }
        if (!is_willow) {
            let exposed = svf_voxel_mat(vec3<i32>(wx - 1, wy, za)) == 0u
                || svf_voxel_mat(vec3<i32>(wx + 1, wy, za)) == 0u
                || svf_voxel_mat(vec3<i32>(wx, wy - 1, za)) == 0u
                || svf_voxel_mat(vec3<i32>(wx, wy + 1, za)) == 0u;
            if (!exposed) {
                continue;
            }
        }
        var air_vox = 3;
        while (air_vox < SVF_MAX_VINE_VOX
            && svf_voxel_mat(vec3<i32>(wx, wy, za - 1 - air_vox)) == 0u) {
            air_vox += 1;
        }
        let bottom_vox = za - air_vox;
        if (bottom_vox < bz_hi && za > bz_lo) {
            best = SvVineInfo(za, air_vox * 4, select(0u, 1u, is_willow), m);
            break;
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

// 2-bit column tag for pure grass columns `(sx, sy)`.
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

// Broadleaf `2 x 2` (`5 cm`) stepped cluster rosette matching `foliage_ref.rs::eval_broad_face`.
fn svf_eval_broad_face(fh: u32, d: i32, lu: i32, lw: i32) -> u32 {
    let cell_id = u32((lu >> 1u) + 2 * (lw >> 1u));
    let ch = hash_u32(fh ^ (cell_id * 0x165667B1u + 0x9E3779B1u));
    if ((ch & 255u) >= 142u) {
        return 0u;
    }
    let reach = 1 + i32((ch >> 8u) % 3u);
    if (d >= reach) {
        return 0u;
    }
    let bu = lu & 1;
    let bw = lw & 1;
    let chip_u = i32((ch >> 10u) & 1u);
    let chip_w = i32((ch >> 11u) & 1u);
    var occ = false;
    if (d == 0) {
        occ = !(bu == chip_u && bw == chip_w);
    } else if (d == 1) {
        let keep_u = i32((ch >> 12u) & 1u);
        let keep_w = i32((ch >> 13u) & 1u);
        occ = !(bu == chip_u && bw == chip_w) && (bu == keep_u || bw == keep_w);
    } else {
        occ = bu == i32((ch >> 14u) & 1u) && bw == i32((ch >> 15u) & 1u);
    }
    if (!occ) {
        return 0u;
    }
    return select(1u, 2u, d >= reach - 1 && (d >= 1 || ((ch >> 16u) & 1u) != 0u));
}

// Conifer spiky needle shoots matching `foliage_ref.rs::eval_needle_face`.
fn svf_eval_needle_face(fh: u32, d: i32, lu: i32, lw: i32) -> u32 {
    for (var s = 0u; s < 3u; s++) {
        let sh = hash_u32(fh ^ (s * 0x85EBCA77u + 0x517CC1B7u));
        if (s == 2u && (sh & 255u) >= 170u) {
            continue;
        }
        let reach = 2 + i32((sh >> 4u) & 1u);
        if (d >= reach) {
            continue;
        }
        let ou = i32(sh & 3u);
        let ow = i32((sh >> 2u) & 3u);
        let su = i32((sh >> 6u) % 3u) - 1;
        let sw = i32((sh >> 8u) % 3u) - 1;
        let pu = clamp(ou + (d * su) / 2, 0, 3);
        let pw = clamp(ow + (d * sw) / 2, 0, 3);
        let spine = lu == pu && lw == pw;
        let barb = d == 1
            && abs(lu - pu) + abs(lw - pw) == 1
            && ((sh >> 10u) & 3u) == u32((lu + lw) & 3);
        if (spine || barb) {
            return select(1u, 2u, d >= reach - 1);
        }
    }
    return 0u;
}

// Willow drooping side twigs & soft cap fringes matching `foliage_ref.rs::eval_willow_face`.
fn svf_eval_willow_face(fh: u32, face_id: u32, d: i32, lu: i32, lw: i32) -> u32 {
    if (face_id >= 4u) {
        let r = svf_eval_broad_face(fh ^ 0x4F1BBCDCu, d, lu, lw);
        return select(0u, r, d <= 1);
    }
    for (var s = 0u; s < 2u; s++) {
        let sh = hash_u32(fh ^ (s * 0xC2B2AE35u + 0x2C1B3C6Du));
        let reach = 2 + i32((sh >> 4u) & 1u);
        if (d >= reach) {
            continue;
        }
        let ou = i32(sh & 3u);
        let ow = 1 + i32((sh >> 2u) % 3u);
        let pw = clamp(ow - d, 0, 3);
        if (lu == ou && (lw == pw || (d == 0 && lw == max(pw - 1, 0)))) {
            return select(1u, 2u, d >= reach - 1);
        }
    }
    return 0u;
}

// 6-face 3D canopy leaf fringe test matching `foliage_ref.rs::cpu_leaf_fringe_cell`.
fn svf_eval_leaf_face(sx: i32, sy: i32, sz: i32, face_id: u32, kind: u32) -> u32 {
    let sub = vec3<i32>(sx & 3, sy & 3, sz & 3);
    let v = vec3<i32>(sx >> 2u, sy >> 2u, sz >> 2u);
    var hv = v;
    var d = 0;
    var lu = 0;
    var lw = 0;
    switch face_id {
        case 0u: { hv.x -= 1; d = sub.x; lu = sub.y; lw = sub.z; }
        case 1u: { hv.x += 1; d = 3 - sub.x; lu = sub.y; lw = sub.z; }
        case 2u: { hv.y -= 1; d = sub.y; lu = sub.x; lw = sub.z; }
        case 3u: { hv.y += 1; d = 3 - sub.y; lu = sub.x; lw = sub.z; }
        case 4u: { hv.z -= 1; d = sub.z; lu = sub.x; lw = sub.y; }
        default: { hv.z += 1; d = 3 - sub.z; lu = sub.x; lw = sub.y; }
    }
    let fh = hash_u32(
        bitcast<u32>(hv.x) * 0x9E3779B1u
            ^ bitcast<u32>(hv.y) * 0x85EBCA77u
            ^ bitcast<u32>(hv.z) * 0xC2B2AE35u
            ^ (face_id * 0x27D4EB2Fu),
    );
    if (kind == 1u) {
        return svf_eval_broad_face(fh, d, lu, lw);
    }
    if (kind == 2u) {
        return svf_eval_needle_face(fh, d, lu, lw);
    }
    return svf_eval_willow_face(fh, face_id, d, lu, lw);
}

// Hanging vine/moss & weeping willow strand test matching `foliage_ref.rs::cpu_vine_strand_cell`.
fn svf_eval_vine_cell(
    sx: i32,
    sy: i32,
    sz: i32,
    z_anchor: i32,
    max_drop_sub: i32,
    is_willow: bool,
) -> u32 {
    let drop_sub = z_anchor * 4 - 1 - sz;
    if (drop_sub < 0 || drop_sub >= max_drop_sub || max_drop_sub < 12) {
        return 0u;
    }
    let wx = sx >> 2u;
    let wy = sy >> 2u;
    let lx = sx & 3;
    let ly = sy & 3;
    let p = svf_noise2d(wx * 4, wy * 4, 5u, 0x91E10DA5u);
    let ah = hash_u32(
        bitcast<u32>(wx) * 0x9E3779B1u
            ^ bitcast<u32>(wy) * 0x85EBCA77u
            ^ bitcast<u32>(z_anchor) * 0x517CC1B7u
            ^ 0xA5A5F0F1u,
    );
    var thresh = 0;
    if (is_willow) {
        let t = clamp((p - 0.30) / 0.45, 0.0, 1.0);
        thresh = i32(55.0 + 135.0 * t);
    } else {
        let t = clamp((p - 0.42) / 0.38, 0.0, 1.0);
        thresh = i32(28.0 + 145.0 * t);
    }
    if (i32(ah & 255u) >= thresh) {
        return 0u;
    }
    let strand_len = min(max_drop_sub, 12 + i32((ah >> 8u) % 29u));
    if (drop_sub >= strand_len) {
        return 0u;
    }
    let ox = i32((ah >> 16u) & 3u);
    let oy = i32((ah >> 18u) & 3u);
    let seg = drop_sub >> 3u;
    let mh = hash_u32(ah ^ (u32(seg) * 0x27D4EB2Fu));
    let dx = select(min(i32(mh & 3u), 2) - 1, 0, seg == 0);
    let dy = select(min(i32((mh >> 2u) & 3u), 2) - 1, 0, seg == 0);
    let px = clamp(ox + dx, 0, 3);
    let py = clamp(oy + dy, 0, 3);
    if (lx == px && ly == py) {
        return select(1u, 2u, drop_sub >= strand_len - 4);
    }
    let manh = abs(lx - px) + abs(ly - py);
    if (!is_willow && drop_sub < 3 && manh == 1 && (((ah >> 20u) & 1u) == u32((lx + ly) & 1))) {
        return 1u;
    }
    if (!is_willow && (drop_sub & 3) == 2 && manh == 1) {
        let side = ((drop_sub >> 2u) ^ i32(ah >> 22u)) & 3;
        var sx_off = 0;
        var sy_off = 0;
        switch side {
            case 0: { sx_off = 1; }
            case 1: { sx_off = -1; }
            case 2: { sy_off = 1; }
            default: { sy_off = -1; }
        }
        if (lx == clamp(px + sx_off, 0, 3) && ly == clamp(py + sy_off, 0, 3)) {
            return 2u;
        }
    }
    return 0u;
}

// Clamps `free_top` to `0..=i32(SUBVOXEL_FREE_STACK_LEN)` before `subvoxel_clear` pushes
// newly freed slots (`Plan 0218 Phase 1`).
@compute @workgroup_size(1, 1, 1)
fn subvoxel_clamp() {
    let cur = atomicLoad(&sv_buf.free_top);
    let clamped = clamp(cur, 0, i32(SUBVOXEL_FREE_STACK_LEN));
    if (clamped != cur) {
        atomicStore(&sv_buf.free_top, clamped);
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
    if (svf_is_slot(old)) {
        let slot = old - 1u;
        let top = atomicAdd(&sv_buf.free_top, 1);
        if (top >= 0 && u32(top) < SUBVOXEL_FREE_STACK_LEN) {
            sv_buf.free_stack[u32(top)] = slot;
        }
        atomicSub(&sv_buf.live_slots, 1u);
    }
}

// Writes the empty sentinel. All bricks queued for `subvoxel_fill` have already had any prior
// slot released by `subvoxel_clear` (or zeroed on full rebuild), so `subvoxel_fill` is strictly
// pop-only on `free_stack`.
fn svf_write_empty(dir_idx: u32) {
    atomicStore(&sv_buf.dir[dir_idx], SUBVOXEL_DIR_EMPTY);
}

var<workgroup> wg_cands: u32;
var<workgroup> wg_skip_write: u32;
var<workgroup> wg_dist_sq_bricks: i32;
var<workgroup> wg_any_flags: atomic<u32>;
var<workgroup> wg_used_flags: atomic<u32>;
var<workgroup> wg_slot: u32;
var<workgroup> wg_grass_mat: atomic<u32>;
var<workgroup> wg_leaf_mat: atomic<u32>;
var<workgroup> wg_vine_willow: atomic<u32>;
var<workgroup> wg_macro_lo: atomic<u32>;
var<workgroup> wg_macro_hi: atomic<u32>;
var<workgroup> wg_zbase: array<i32, 64>;
var<workgroup> wg_ceil: array<i32, 64>;
var<workgroup> wg_air_mask: array<u32, 64>;
var<workgroup> wg_leaf_pad: array<u32, 100>;
var<workgroup> wg_vine_anchor: array<i32, 64>;
var<workgroup> wg_vine_drop: array<i32, 64>;
var<workgroup> wg_vine_kind: array<u32, 64>;
var<workgroup> wg_occ: array<u32, 1024>;
var<workgroup> wg_col_leaf: array<atomic<u32>, 32>;
var<workgroup> wg_col_vine: array<atomic<u32>, 32>;
var<workgroup> wg_col_tip: array<atomic<u32>, 32>;

fn svf_pad_leaf_kind(px: i32, py: i32, pz: i32) -> u32 {
    return (wg_leaf_pad[u32(px + 10 * py)] >> (2u * u32(pz))) & 3u;
}

fn svf_neighbor_zbase(nsx: i32, nsy: i32, b_vox: vec3<i32>, zb_self: i32) -> i32 {
    let nlx = (nsx >> 2u) - b_vox.x;
    let nly = (nsy >> 2u) - b_vox.y;
    if (nlx >= 0 && nlx < 8 && nly >= 0 && nly < 8) {
        return wg_zbase[u32(nlx + 8 * nly)];
    }
    return zb_self;
}

fn svf_eval_grass_cell(
    sx: i32,
    sy: i32,
    sz: i32,
    zb_self: i32,
    ceil_self: i32,
    b_vox: vec3<i32>,
) -> bool {
    let vz = sz >> 2u;

    // 1. Wildflower stalk & `+` blossom in enclosing `8 x 8` sub-voxel cell.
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

// Fills one world brick per workgroup (`8 x 8` threads): fast-rejects bricks without active
// grass/foliage/vine hosts, evaluates `32^3` occupancy in shared memory first, writes the
// non-allocating `SUBVOXEL_DIR_EMPTY` sentinel with `0` pool slots when empty, and allocates
// and publishes a `4,400 B` slot only when non-empty.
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
    if (lid < 32u) {
        atomicStore(&wg_col_leaf[lid], 0u);
        atomicStore(&wg_col_vine[lid], 0u);
        atomicStore(&wg_col_tip[lid], 0u);
    }
    if (lid == 0u) {
        wg_cands = 0u;
        wg_skip_write = 0u;
        let db = b - sv.cam_brick.xyz;
        wg_dist_sq_bricks = db.x * db.x + db.y * db.y + db.z * db.z;
        atomicStore(&wg_any_flags, 0u);
        atomicStore(&wg_used_flags, 0u);
        atomicStore(&wg_grass_mat, 0xFFFFu);
        atomicStore(&wg_leaf_mat, 0xFFFFu);
        atomicStore(&wg_vine_willow, 0u);
        atomicStore(&wg_macro_lo, 0u);
        atomicStore(&wg_macro_hi, 0u);
        wg_slot = 0xFFFFFFFFu;
        if (in_range) {
            // Wave 2 of a 3D full rebuild skips bricks already populated by Wave 1's inner core.
            if (sv.pool_info.w == 0u && atomicLoad(&sv_buf.dir[dir_idx]) != 0u) {
                wg_cands = 0u;
                wg_skip_write = 1u;
            } else {
                let grass_on = (sv.origin_mode.w & 1) != 0;
                let fringes_on = (sv.origin_mode.w & 2) != 0;
                let vines_on = (sv.origin_mode.w & 8) != 0;
                let e_cur = svf_brick_entry(b);
                let cur_uniform_solid = e_cur != 0u && (e_cur & FULL_BIT) == 0u;
                let r_cur = svf_brick_roles(e_cur);
                let b_ctr_m = (vec3<f32>(b * 8) + 4.0 - sv.cam_radius.xyz) * params.voxel_size;
                let dist2_m = dot(b_ctr_m, b_ctr_m);
                let r_fol = sv.taper.w + 0.8;
                let r_vine = sv.push_origin.w + 0.8;
                let in_fol = fringes_on && dist2_m <= r_fol * r_fol;
                let in_vine = vines_on && dist2_m <= r_vine * r_vine;
                var cands = 0u;
                if (!cur_uniform_solid) {
                    if (grass_on) {
                        let r_below = svf_brick_roles(svf_brick_entry(b - vec3<i32>(0, 0, 1)));
                        if (((r_cur | r_below) & 1u) != 0u) {
                            cands |= 1u;
                        }
                    }
                    if (in_fol) {
                        var rl = r_cur;
                        if ((rl & 6u) == 0u) {
                            rl |= svf_brick_roles(svf_brick_entry(b - vec3<i32>(1, 0, 0)))
                                | svf_brick_roles(svf_brick_entry(b + vec3<i32>(1, 0, 0)))
                                | svf_brick_roles(svf_brick_entry(b - vec3<i32>(0, 1, 0)))
                                | svf_brick_roles(svf_brick_entry(b + vec3<i32>(0, 1, 0)))
                                | svf_brick_roles(svf_brick_entry(b - vec3<i32>(0, 0, 1)))
                                | svf_brick_roles(svf_brick_entry(b + vec3<i32>(0, 0, 1)));
                        }
                        if ((rl & 6u) != 0u) {
                            cands |= 2u;
                        }
                    }
                    if (in_vine) {
                        var rv = r_cur;
                        if ((rv & 16u) == 0u) {
                            rv |= svf_brick_roles(svf_brick_entry(b + vec3<i32>(0, 0, 1)))
                                | svf_brick_roles(svf_brick_entry(b + vec3<i32>(0, 0, 2)));
                        }
                        if ((rv & 16u) != 0u) {
                            cands |= 4u;
                        }
                    }
                }
                wg_cands = cands;
            }
        }
    }
    workgroupBarrier();

    let cands = wg_cands;
    if (cands == 0u) {
        if (lid == 0u && in_range && wg_skip_write == 0u) {
            svf_write_empty(dir_idx);
        }
        return;
    }

    let b_vox = b * 8;
    let wx = b_vox.x + i32(lid_v.x);
    let wy = b_vox.y + i32(lid_v.y);

    // Per-column air mask inside brick `b`.
    var air_bits = 0u;
    for (var lz = 0; lz < 8; lz++) {
        if (svf_voxel_mat(vec3<i32>(wx, wy, b_vox.z + lz)) == 0u) {
            air_bits |= 1u << u32(lz);
        }
    }
    wg_air_mask[lid] = air_bits;

    // 1. Grass column discovery.
    if ((cands & 1u) != 0u) {
        let col = svf_find_column(wx, wy, b.z);
        wg_zbase[lid] = col.z_base;
        wg_ceil[lid] = col.ceil_z;
        if (col.z_base != SV_NO_GRASS) {
            atomicOr(&wg_any_flags, 1u);
            atomicMin(&wg_grass_mat, col.host_mat);
        }
    } else {
        wg_zbase[lid] = SV_NO_GRASS;
        wg_ceil[lid] = b_vox.z + 8;
    }

    // 2. Cooperative `10 x 10 x 10` leaf-kind neighborhood cache (`100` columns x 20 bits).
    if ((cands & 2u) != 0u) {
        for (var idx = lid; idx < 100u; idx += 64u) {
            let px = i32(idx % 10u) - 1;
            let py = i32(idx / 10u) - 1;
            var packed = 0u;
            var found_leaf = false;
            for (var pz = 0; pz < 10; pz++) {
                let m = svf_voxel_mat(vec3<i32>(b_vox.x + px, b_vox.y + py, b_vox.z + pz - 1));
                let lk = svf_leaf_kind(m);
                if (lk != 0u) {
                    packed |= lk << (2u * u32(pz));
                    atomicMin(&wg_leaf_mat, m);
                    found_leaf = true;
                }
            }
            wg_leaf_pad[idx] = packed;
            if (found_leaf) {
                atomicOr(&wg_any_flags, 2u);
            }
        }
    }

    // 3. Overhang hanging vine / willow-drape column discovery.
    if ((cands & 4u) != 0u && air_bits != 0u) {
        let vi = svf_find_vine_column(wx, wy, b.z);
        wg_vine_anchor[lid] = vi.z_anchor;
        wg_vine_drop[lid] = vi.max_drop_sub;
        wg_vine_kind[lid] = vi.is_willow;
        if (vi.z_anchor != SV_NO_VINE) {
            atomicOr(&wg_any_flags, 4u);
            if (vi.is_willow != 0u) {
                atomicMin(&wg_leaf_mat, vi.anchor_mat);
                atomicStore(&wg_vine_willow, 1u);
            }
        }
    } else {
        wg_vine_anchor[lid] = SV_NO_VINE;
        wg_vine_drop[lid] = 0;
        wg_vine_kind[lid] = 0u;
    }
    workgroupBarrier();

    let any_flags = atomicLoad(&wg_any_flags);
    if (any_flags == 0u) {
        if (lid == 0u) {
            svf_write_empty(dir_idx);
        }
        return;
    }

    let do_grass = (any_flags & 1u) != 0u;
    let do_leaf = (any_flags & 2u) != 0u;
    let do_vine = (any_flags & 4u) != 0u;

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
        var row_used = 0u;
        var row_leaf_cols = 0u;
        var row_vine_cols = 0u;
        var row_tip_cols = 0u;
        let mz = cz >> 3u;
        let my = cy >> 3u;
        let py_pad = i32(ly) + 1;
        let pz_pad = i32(lz) + 1;

        var nk0 = 0u;
        var nk1 = 0u;
        var nk2 = 0u;
        var nk3 = 0u;
        var nk4 = 0u;
        var nk5 = 0u;
        var has_nk = false;

        for (var cx = 0u; cx < 32u; cx++) {
            let lx = cx >> 2u;
            let col_idx = lx + 8u * ly;
            if ((cx & 3u) == 0u) {
                has_nk = false;
                if (do_leaf && ((wg_air_mask[col_idx] >> lz) & 1u) != 0u) {
                    let px_pad = i32(lx) + 1;
                    nk0 = svf_pad_leaf_kind(px_pad - 1, py_pad, pz_pad);
                    nk1 = svf_pad_leaf_kind(px_pad + 1, py_pad, pz_pad);
                    nk2 = svf_pad_leaf_kind(px_pad, py_pad - 1, pz_pad);
                    nk3 = svf_pad_leaf_kind(px_pad, py_pad + 1, pz_pad);
                    nk4 = svf_pad_leaf_kind(px_pad, py_pad, pz_pad - 1);
                    nk5 = svf_pad_leaf_kind(px_pad, py_pad, pz_pad + 1);
                    has_nk = (nk0 | nk1 | nk2 | nk3 | nk4 | nk5) != 0u;
                }
            }
            if (((wg_air_mask[col_idx] >> lz) & 1u) == 0u) {
                continue;
            }
            let sx = b_vox.x * 4 + i32(cx);
            var hit_cell = false;

            if (do_grass) {
                let zb = wg_zbase[col_idx];
                if (zb != SV_NO_GRASS) {
                    let cz_ceil = wg_ceil[col_idx];
                    if (svf_eval_grass_cell(sx, sy, sz, zb, cz_ceil, b_vox)) {
                        hit_cell = true;
                        row_used |= 1u;
                    }
                }
            }
            if (!hit_cell && has_nk) {
                var lr = 0u;
                if (nk0 != 0u) { lr = max(lr, svf_eval_leaf_face(sx, sy, sz, 0u, nk0)); }
                if (nk1 != 0u) { lr = max(lr, svf_eval_leaf_face(sx, sy, sz, 1u, nk1)); }
                if (nk2 != 0u) { lr = max(lr, svf_eval_leaf_face(sx, sy, sz, 2u, nk2)); }
                if (nk3 != 0u) { lr = max(lr, svf_eval_leaf_face(sx, sy, sz, 3u, nk3)); }
                if (nk4 != 0u) { lr = max(lr, svf_eval_leaf_face(sx, sy, sz, 4u, nk4)); }
                if (nk5 != 0u) { lr = max(lr, svf_eval_leaf_face(sx, sy, sz, 5u, nk5)); }
                if (lr != 0u) {
                    hit_cell = true;
                    row_used |= 2u;
                    row_leaf_cols |= 1u << cx;
                    if (lr == 2u) {
                        row_tip_cols |= 1u << cx;
                    }
                }
            }
            if (!hit_cell && do_vine) {
                let za = wg_vine_anchor[col_idx];
                if (za != SV_NO_VINE) {
                    let vr = svf_eval_vine_cell(
                        sx,
                        sy,
                        sz,
                        za,
                        wg_vine_drop[col_idx],
                        wg_vine_kind[col_idx] != 0u,
                    );
                    if (vr != 0u) {
                        hit_cell = true;
                        row_used |= 4u;
                        row_vine_cols |= 1u << cx;
                        if (vr == 2u) {
                            row_tip_cols |= 1u << cx;
                        }
                    }
                }
            }

            if (hit_cell) {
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
        if (row_macro_lo != 0u) { atomicOr(&wg_macro_lo, row_macro_lo); }
        if (row_macro_hi != 0u) { atomicOr(&wg_macro_hi, row_macro_hi); }
        if (row_used != 0u) { atomicOr(&wg_used_flags, row_used); }
        if (row_leaf_cols != 0u) { atomicOr(&wg_col_leaf[cy], row_leaf_cols); }
        if (row_vine_cols != 0u) { atomicOr(&wg_col_vine[cy], row_vine_cols); }
        if (row_tip_cols != 0u) { atomicOr(&wg_col_tip[cy], row_tip_cols); }
    }
    workgroupBarrier();

    let mlo = atomicLoad(&wg_macro_lo);
    let mhi = atomicLoad(&wg_macro_hi);
    let used_flags = atomicLoad(&wg_used_flags);
    if ((mlo | mhi) == 0u || used_flags == 0u) {
        if (lid == 0u) {
            svf_write_empty(dir_idx);
        }
        return;
    }

    let slot_words = sv.pool_info.x;
    let max_slots = sv.pool_info.y;
    if (lid == 0u) {
        let existing = atomicLoad(&sv_buf.dir[dir_idx]);
        if (svf_is_slot(existing)) {
            wg_slot = existing - 1u;
        } else {
            // Distance-priority headroom reserve: when foliage + grass approach pool capacity,
            // outer-ring bricks (`> 20 m`, taper zone) defer cleanly so near canopy, vines and
            // foreground grass keep `384` free slots without thrashing (re-filled automatically
            // by the inner sphere shell as the camera approaches).
            let live = atomicLoad(&sv_buf.live_slots);
            let outer_defer = (sv.origin_mode.w & 10) != 0
                && wg_dist_sq_bricks > 625
                && live + 384u >= max_slots;
            if (outer_defer) {
                svf_write_empty(dir_idx);
            } else {
                var s = 0xFFFFFFFFu;
                var cur = atomicLoad(&sv_buf.free_top);
                for (var attempt = 0u; attempt < SUBVOXEL_FREE_STACK_LEN; attempt++) {
                    if (cur <= 0) {
                        break;
                    }
                    let top = min(cur, i32(SUBVOXEL_FREE_STACK_LEN));
                    let res = atomicCompareExchangeWeak(&sv_buf.free_top, cur, top - 1);
                    if (res.exchanged) {
                        let cand = sv_buf.free_stack[u32(top - 1)];
                        if (cand < max_slots) {
                            s = cand;
                        }
                        break;
                    }
                    cur = res.old_value;
                }
                if (s == 0xFFFFFFFFu) {
                    var cur_c = atomicLoad(&sv_buf.alloc_cursor);
                    for (var attempt = 0u; attempt < max_slots; attempt++) {
                        if (cur_c >= max_slots) {
                            break;
                        }
                        let res = atomicCompareExchangeWeak(&sv_buf.alloc_cursor, cur_c, cur_c + 1u);
                        if (res.exchanged) {
                            s = cur_c;
                            break;
                        }
                        cur_c = res.old_value;
                    }
                }
                if (s < max_slots) {
                    atomicAdd(&sv_buf.live_slots, 1u);
                    wg_slot = s;
                } else {
                    atomicAdd(&sv_buf.overflow_count, 1u);
                    svf_write_empty(dir_idx);
                }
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
    let leaf_bits = atomicLoad(&wg_col_leaf[tag_cy]);
    let vine_bits = atomicLoad(&wg_col_vine[tag_cy]);
    let tip_bits = atomicLoad(&wg_col_tip[tag_cy]);
    let has_grass = (used_flags & 1u) != 0u;
    let has_leaf = (used_flags & 2u) != 0u;
    let has_vine = (used_flags & 4u) != 0u;
    var col_tags = 0u;
    for (var k = 0u; k < 16u; k++) {
        let cx = tag_cx0 + k;
        let is_vine = ((vine_bits >> cx) & 1u) != 0u;
        let is_leaf = ((leaf_bits >> cx) & 1u) != 0u;
        let is_tip = ((tip_bits >> cx) & 1u) != 0u;
        var tag = 0u;
        if (!has_grass) {
            if (has_leaf && has_vine) {
                tag = select(select(0u, 1u, is_tip), select(2u, 3u, is_tip), is_vine);
            } else {
                tag = select(0u, 1u, is_tip);
            }
        } else if (is_vine && !is_leaf) {
            tag = select(2u, 3u, is_tip);
        } else if (is_leaf) {
            tag = select(0u, 1u, is_tip);
        } else {
            let tag_sx = b_vox.x * 4 + i32(cx);
            tag = svf_column_tag(tag_sx, tag_sy);
        }
        col_tags |= (tag & 3u) << (2u * k);
    }
    sv_buf.pool[payload_base + 1024u + lid] = col_tags;

    // Header words `4..12`: grass `z_base` nibbles when `has_grass`, else vine ceiling anchors
    // (`0` = no vine in column, `1..15` = `clamp(z_anchor - b_vox.z, 1, 15)`).
    if (lid < 8u) {
        var nibbles = 0u;
        for (var j = 0u; j < 8u; j++) {
            let ci = lid * 8u + j;
            var enc = 0u;
            if (has_grass) {
                let zb = wg_zbase[ci];
                if (zb != SV_NO_GRASS) {
                    enc = u32(clamp(zb - b_vox.z + 7, 1, 14));
                } else if (wg_vine_anchor[ci] != SV_NO_VINE) {
                    enc = 15u;
                }
            } else if (has_vine) {
                let za = wg_vine_anchor[ci];
                if (za != SV_NO_VINE) {
                    enc = u32(clamp(za - b_vox.z, 1, 15));
                }
            }
            nibbles |= enc << (4u * j);
        }
        sv_buf.pool[slot_base + 4u + lid] = nibbles;
    }

    if (lid == 0u) {
        let g_mat = atomicLoad(&wg_grass_mat) & 0xFFFFu;
        let l_mat = atomicLoad(&wg_leaf_mat) & 0xFFFFu;
        let vine_mat = u32(max(sv.cam_brick.w, 0)) & 0xFFFFu;
        let w_flag = select(0u, 8u, atomicLoad(&wg_vine_willow) != 0u);
        sv_buf.pool[slot_base + 0u] = mlo;
        sv_buf.pool[slot_base + 1u] = mhi;
        sv_buf.pool[slot_base + 2u] = g_mat | (l_mat << 16u);
        sv_buf.pool[slot_base + 3u] = (used_flags & 7u) | w_flag | (vine_mat << 16u);
        atomicStore(&sv_buf.dir[dir_idx], slot + 1u);
    }
}
