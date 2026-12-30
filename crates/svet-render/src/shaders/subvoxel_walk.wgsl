// Inline hierarchical bitmask DDA for the cosmetic near-camera `2.5 cm` (`4x`) sub-voxel
// vegetation ring: meadow grass & wildflowers (`Plan 0127`), 6-face canopy leaf fringes and
// hanging vine/moss strands (`Plan 0174`), with ray-shear directional gust wind and entity
// push-bending (`ADR-0129`). Compiled into `HIT_MODULES` right before `hit.wgsl`.
//
// Bindings, group 1 (appended to `Marcher::layout`):
//  12  uniform        subvoxel       `SvWalkUniform`: directory origin, active mode bitmask,
//                                    camera eye + radii, taper constants, slot stride, wind & push
//  13  storage, read  subvoxel_data  unified fixed-reservation sub-voxel buffer (`SUBVOXEL_DIR_BASE`
//                                    128x128x32 toroidal directory + `SUBVOXEL_POOL_BASE` pool, or
//                                    16-byte zero sentinel while inactive)
//  14  texture_2d     subvoxel_push  camera-centered `128 x 128` `Rg16Float` decaying entity push
//                                    vectors `(px, py)` in world voxels (`64 KiB`, or `1x1` zero)

struct SvWalkUniform {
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

@group(1) @binding(12) var<uniform> subvoxel: SvWalkUniform;
@group(1) @binding(13) var<storage, read> subvoxel_data: array<u32>;
@group(1) @binding(14) var subvoxel_push: texture_2d<f32>;

const SVW_DIR_CROWN_MID: u32 = 0xFFFFFFFEu;
const SVW_MAT_MASK_BASE: u32 = 16u;
const SVW_FOLIAGE_TAPER_M: f32 = 4.0;
const SVW_VINE_TAPER_M: f32 = 4.0;

struct SvHit {
    found: bool,
    t: f32,
    p: vec3<f32>,
    n: vec3<f32>,
    host_mat: u32,
    variant: u32,
    host_vox: vec3<i32>,
    axis: i32,
};

fn svw_is_slot(entry: u32) -> bool {
    return entry != 0u && entry < SVW_DIR_CROWN_MID;
}

fn svw_mat_roles(m: u32) -> u32 {
    if (m == 0u || m >= 16384u) {
        return 0u;
    }
    return (subvoxel_data[SVW_MAT_MASK_BASE + (m >> 3u)] >> ((m & 7u) * 4u)) & 15u;
}

// Level-0 opaque material id at world voxel `v` (`0u` for air, absent, LOD or translucent).
fn svw_voxel_mat(v: vec3<i32>) -> u32 {
    let chunk = vec3<i32>(v.x >> 6u, v.y >> 6u, v.z >> 6u);
    let t = chunk_table_at(chunk);
    if (t == ABSENT || (t & (EMPTY_BIT | LOD_BIT)) != 0u) {
        return 0u;
    }
    let lc = vec3<u32>(v - chunk * 64);
    let b = lc >> vec3<u32>(3u);
    let entry = chunk_records[(t & RECORD_MASK) * RECORD_WORDS + ENTRY_WORD + b.x + 8u * (b.y + 8u * b.z)];
    if (entry == 0u) {
        return 0u;
    }
    if ((entry & FULL_BIT) == 0u) {
        if ((entry & TRANSLUCENT_BIT) != 0u) {
            return 0u;
        }
        return entry & MATERIAL_MASK;
    }
    let l = lc & vec3<u32>(7u);
    let idx = l.x + 8u * (l.y + 8u * l.z);
    let slot = shard_index(entry & UNIT_MASK, 0u, params.units_per_shard);
    let mask = shard_word(slot.x, slot.y + idx / 32u);
    if ((mask & (1u << (idx % 32u))) == 0u) {
        return 0u;
    }
    let cls = (entry >> CLASS_SHIFT) & 7u;
    if (cls == CLASS_WIDE) {
        let w = shard_word(slot.x, slot.y + PAYLOAD_WORD + idx / 2u);
        return (w >> ((idx & 1u) * 16u)) & 0xFFFFu;
    }
    let planes = class_planes(cls);
    var p_idx = 0u;
    for (var bit = 0u; bit < planes; bit++) {
        let pw = shard_word(slot.x, slot.y + PAYLOAD_WORD + UNIT_WORDS * bit + idx / 32u);
        p_idx |= ((pw >> (idx % 32u)) & 1u) << bit;
    }
    let hw = shard_word(slot.x, slot.y + HEADER_WORD + p_idx / 2u);
    return (hw >> ((p_idx & 1u) * 16u)) & 0xFFFFu;
}

// Finds the exact adjacent host leaf material around `v` prioritized by sub-voxel offset `sub`,
// evaluated once on hit (never per DDA step) so multi-species canopies and low bushes match each
// host voxel's palette row. Uses explicit `if` guards (never `select` over storage reads).
fn svw_host_leaf_mat(v: vec3<i32>, sub: vec3<i32>) -> u32 {
    let sx = select(1, -1, sub.x <= 1);
    let sy = select(1, -1, sub.y <= 1);
    let sz = select(1, -1, sub.z <= 1);
    let mx = svw_voxel_mat(v + vec3<i32>(sx, 0, 0));
    if ((svw_mat_roles(mx) & 6u) != 0u) { return mx; }
    let my = svw_voxel_mat(v + vec3<i32>(0, sy, 0));
    if ((svw_mat_roles(my) & 6u) != 0u) { return my; }
    let mz = svw_voxel_mat(v + vec3<i32>(0, 0, sz));
    if ((svw_mat_roles(mz) & 6u) != 0u) { return mz; }
    let ox = svw_voxel_mat(v - vec3<i32>(sx, 0, 0));
    if ((svw_mat_roles(ox) & 6u) != 0u) { return ox; }
    let oy = svw_voxel_mat(v - vec3<i32>(0, sy, 0));
    if ((svw_mat_roles(oy) & 6u) != 0u) { return oy; }
    let oz = svw_voxel_mat(v - vec3<i32>(0, 0, sz));
    if ((svw_mat_roles(oz) & 6u) != 0u) { return oz; }
    return 0u;
}

fn svw_dir_idx(b: vec3<i32>) -> u32 {
    let x = u32(b.x & 127);
    let y = u32(b.y & 127);
    let z = u32(b.z & 31);
    return x + 128u * (y + 128u * z);
}

fn svw_col_nibble(slot_base: u32, lx: u32, ly: u32) -> u32 {
    let col = lx + 8u * ly;
    let w = subvoxel_data[slot_base + 4u + (col >> 3u)];
    return (w >> ((col & 7u) * 4u)) & 15u;
}

fn svw_z_base_local(slot_base: u32, lx: u32, ly: u32) -> i32 {
    return i32(svw_col_nibble(slot_base, lx, ly)) - 7;
}

fn svw_read_cell(payload_base: u32, c: vec3<u32>) -> u32 {
    let w_idx = c.y + 32u * c.z;
    let word = subvoxel_data[payload_base + w_idx];
    return (word >> c.x) & 1u;
}

fn svw_read_col_tag(payload_base: u32, cx: u32, cy: u32) -> u32 {
    let col_linear = cx + 32u * cy;
    let word = subvoxel_data[payload_base + 1024u + (col_linear >> 4u)];
    return (word >> ((col_linear & 15u) * 2u)) & 3u;
}

// Bilinear sample of the camera-centered `128 x 128` decaying entity push field (world voxels).
fn svw_sample_push(world_xy: vec2<f32>) -> vec2<f32> {
    if (subvoxel.wind_time.w <= 0.5) {
        return vec2<f32>(0.0);
    }
    let g = (world_xy - subvoxel.push_origin.xy) * subvoxel.push_origin.z - 0.5;
    let i0 = vec2<i32>(floor(g));
    if (i0.x < 0 || i0.y < 0 || i0.x >= 127 || i0.y >= 127) {
        return vec2<f32>(0.0);
    }
    let f = g - vec2<f32>(i0);
    let c00 = textureLoad(subvoxel_push, i0, 0).xy;
    let c10 = textureLoad(subvoxel_push, i0 + vec2<i32>(1, 0), 0).xy;
    let c01 = textureLoad(subvoxel_push, i0 + vec2<i32>(0, 1), 0).xy;
    let c11 = textureLoad(subvoxel_push, i0 + vec2<i32>(1, 1), 0).xy;
    return mix(mix(c00, c10, f.x), mix(c01, c11, f.x), f.y);
}

// Stateless world-space directional gust displacement at `flex = 1.0` (`h = 5.0` voxels), matching
// `settings/wind.rs::Wind::displacement_vox` and `fsr2/input.wgsl::sv_wind_disp`. Returns exact
// `vec2(0.0)` when `strength <= 0.0` (`ADR-0076` rule 1).
fn svw_wind_base(world_xy: vec2<f32>, time_s: f32) -> vec2<f32> {
    let strength = subvoxel.wind_params.z;
    if (strength <= 0.0) {
        return vec2<f32>(0.0);
    }
    let dir = subvoxel.wind_params.xy;
    let perp = vec2<f32>(-dir.y, dir.x);
    let k = subvoxel.wind_params.w;
    let speed = subvoxel.wind_time.x;
    let pos_m = world_xy * params.voxel_size;
    let u = dot(pos_m, dir);
    let v = dot(pos_m, perp);
    let phase1 = k * (u - speed * time_s) + 0.55 * sin(0.65 * k * v);
    let gust1 = 0.5 + 0.5 * sin(phase1);
    let phase2 = 2.13 * k * (u - 1.25 * speed * time_s) + 1.37 * k * v + 1.7;
    let gust2 = 0.5 + 0.5 * sin(phase2);
    let gust = 0.28 + 0.52 * (gust1 * gust1) + 0.20 * gust2;
    let flutter = sin(2.4 * (pos_m.x * 1.3 + pos_m.y * 0.9) - (2.2 + 0.55 * speed) * time_s);
    let amp = min(strength * 0.18, 2.2);
    return dir * (amp * gust) + perp * (amp * 0.16 * flutter);
}

// Coherent tree-crown bough sway in world voxels matching `wind.rs::Wind::crown_displacement_vox`
// and `fsr2/input.wgsl::sv_crown_bough_disp`. Exact `vec2(0.0)` at `strength <= 0.0`.
fn svw_crown_bough_disp(world_xyz: vec3<f32>, time_s: f32) -> vec2<f32> {
    let strength = subvoxel.wind_params.z;
    if (strength <= 0.0) {
        return vec2<f32>(0.0);
    }
    let dir = subvoxel.wind_params.xy;
    let perp = vec2<f32>(-dir.y, dir.x);
    let k = subvoxel.wind_params.w * 0.55;
    let speed = subvoxel.wind_time.x;
    let pos_m = world_xyz * params.voxel_size;
    let u = dot(pos_m.xy, dir);
    let v = dot(pos_m.xy, perp);
    let phase1 = k * (u - 0.68 * speed * time_s) + 0.45 * sin(0.5 * k * v) + 0.14 * pos_m.z;
    let gust1 = 0.5 + 0.5 * sin(phase1);
    let phase2 = 1.65 * k * (u - 0.92 * speed * time_s) + 0.85 * k * v + 1.1;
    let gust2 = 0.5 + 0.5 * sin(phase2);
    let sway = 0.25 + 0.55 * gust1 + 0.20 * gust2;
    let cross_w = sin(0.75 * k * (u + 0.5 * v) - (0.9 + 0.32 * speed) * time_s);
    let amp = min(strength * 0.095, 1.05);
    var disp = dir * (amp * sway) + perp * (amp * 0.22 * cross_w);
    let dlen = length(disp);
    if (dlen > 1.25) {
        disp *= 1.25 / dlen;
    }
    return disp;
}

// High-frequency fine leaf-fringe flutter (`<= 0.18` voxels) layered on `svw_crown_bough_disp`.
fn svw_leaf_flutter(world_xyz: vec3<f32>, time_s: f32) -> vec2<f32> {
    let strength = subvoxel.wind_params.z;
    if (strength <= 0.0) {
        return vec2<f32>(0.0);
    }
    let dir = subvoxel.wind_params.xy;
    let perp = vec2<f32>(-dir.y, dir.x);
    let speed = subvoxel.wind_time.x;
    let p_m = world_xyz * params.voxel_size;
    let f1 = sin(4.2 * (p_m.x * 1.1 + p_m.y * 0.7 + p_m.z * 0.9) - (3.1 + 0.75 * speed) * time_s);
    let f2 = sin(5.1 * (p_m.y * 1.2 - p_m.x * 0.8 + p_m.z * 0.6) - (2.6 + 0.65 * speed) * time_s + 1.3);
    let amp = min(strength * 0.022, 0.18);
    return dir * (amp * f1) + perp * (amp * 0.75 * f2);
}

// Pendulum hanging vine/willow base sway vector (at `pend = 1.0`, before depth scaling) in
// world voxels, matching `wind.rs::Wind::vine_displacement_vox` and `fsr2/input.wgsl::sv_vine_disp`.
// Hoisted out of the fine DDA loop so per-cell evaluation is a pure multiply-add with exact
// `vec2(0.0)` at `strength <= 0.0` and `drop_vox <= 0.0`.
fn svw_vine_base(world_xyz: vec3<f32>, time_s: f32) -> vec2<f32> {
    let strength = subvoxel.wind_params.z;
    if (strength <= 0.0) {
        return vec2<f32>(0.0);
    }
    let dir = subvoxel.wind_params.xy;
    let perp = vec2<f32>(-dir.y, dir.x);
    let k = subvoxel.wind_params.w;
    let speed = subvoxel.wind_time.x;
    let pos_m = world_xyz * params.voxel_size;
    let u = dot(pos_m.xy, dir);
    let v = dot(pos_m.xy, perp);
    let phase1 = k * (u - speed * time_s) + 0.50 * sin(0.65 * k * v);
    let gust1 = 0.5 + 0.5 * sin(phase1);
    let phase2 = 1.85 * k * (u - 1.15 * speed * time_s) + 1.10 * k * v + 2.3;
    let gust2 = 0.5 + 0.5 * sin(phase2);
    let gust = 0.25 + 0.55 * (gust1 * gust1) + 0.20 * gust2;
    let pend_osc = sin(1.65 * time_s + 0.75 * (pos_m.x * 1.1 - pos_m.y * 0.85));
    let amp = min(strength * 0.14, 1.65);
    return dir * (amp * gust) + perp * (amp * 0.32 * pend_osc);
}

fn svw_vine_scale(v_base: vec2<f32>, drop_vox: f32) -> vec2<f32> {
    if (drop_vox <= 0.0) {
        return vec2<f32>(0.0);
    }
    let d_norm = clamp(drop_vox / 6.0, 0.0, 1.5);
    let pend = d_norm * (0.45 + 0.55 * d_norm);
    var disp = v_base * pend;
    let dlen = length(disp);
    if (dlen > 1.65) {
        disp *= 1.65 / dlen;
    }
    return disp;
}

// Deterministic `5`-hue wildflower species in `0u..5u` matching `subvoxel/ring.rs::cpu_flower_species`.
fn svw_flower_species(sx: i32, sy: i32) -> u32 {
    let fx = sx >> 3u;
    let fy = sy >> 3u;
    let dx = fx >> 4u;
    let dy = fy >> 4u;
    let drift_h = hash_u32(
        bitcast<u32>(dx) * 0x9E3779B1u ^ bitcast<u32>(dy) * 0x85EBCA77u ^ 0x6A09E667u,
    );
    let cell_h = hash_u32(
        bitcast<u32>(fx) * 0x85EBCA77u ^ bitcast<u32>(fy) * 0xC2B2AE35u ^ 0xBB67AE85u,
    );
    if ((cell_h & 3u) == 0u) {
        return (cell_h >> 8u) % 5u;
    }
    return (drift_h >> 8u) % 5u;
}

// Resolves meadow grass `rec.subvoxel` variant (`1u..=11u`) from column tag and cell height.
fn svw_grass_variant(payload_base: u32, b: vec3<i32>, c: vec3<u32>, h_vox: f32) -> u32 {
    let tag = svw_read_col_tag(payload_base, c.x, c.y);
    if (tag == 3u) {
        let below_air = c.z > 0u && svw_read_cell(payload_base, vec3<u32>(c.x, c.y, c.z - 1u)) == 0u;
        let above_air = c.z >= 31u || svw_read_cell(payload_base, vec3<u32>(c.x, c.y, c.z + 1u)) == 0u;
        let above2_air = c.z >= 30u || svw_read_cell(payload_base, vec3<u32>(c.x, c.y, c.z + 2u)) == 0u;
        if (below_air || (above_air && h_vox >= 2.25) || (above2_air && h_vox >= 2.75)) {
            let sx = b.x * 32 + i32(c.x);
            let sy = b.y * 32 + i32(c.y);
            let sp = svw_flower_species(sx, sy);
            if (sp == 0u && !below_air && above_air) {
                return 8u;
            }
            return 7u + sp;
        }
        return 6u;
    }
    if (h_vox < 1.1) {
        return 1u;
    }
    if (tag == 1u) {
        return 4u;
    }
    if (tag == 2u) {
        return 5u;
    }
    return select(3u, 2u, h_vox < 2.8);
}

fn svw_face_normal(d: vec3<f32>, axis: i32) -> vec3<f32> {
    if (axis < 0) {
        return vec3<f32>(0.0, 0.0, 1.0);
    }
    return select(vec3<f32>(0.0), vec3<f32>(-sign(d[axis])), axis_mask(axis));
}

fn svw_macro_bit(macro_lo: u32, macro_hi: u32, mc: vec3<i32>) -> bool {
    if (any(mc < vec3<i32>(0)) || any(mc > vec3<i32>(3))) {
        return false;
    }
    let mb = u32(mc.x + 4 * (mc.y + 4 * mc.z));
    return select((macro_hi >> (mb - 32u)) & 1u, (macro_lo >> mb) & 1u, mb < 32u) != 0u;
}

struct SvCellSample {
    occ: u32,
    payload: u32,
    brick: vec3<i32>,
    cell: vec3<u32>,
};

// Samples rest sub-voxel `rc` relative to brick `b`, seamlessly crossing into a neighbor brick
// when wind or entity push bends vegetation across a brick edge.
fn svw_sample_rest_cell(b: vec3<i32>, payload_base: u32, rc: vec3<i32>) -> SvCellSample {
    if (rc.x >= 0 && rc.x < 32 && rc.y >= 0 && rc.y < 32 && rc.z >= 0 && rc.z < 32) {
        let cu = vec3<u32>(rc);
        return SvCellSample(svw_read_cell(payload_base, cu), payload_base, b, cu);
    }
    let ox = select(select(0, 1, rc.x >= 32), -1, rc.x < 0);
    let oy = select(select(0, 1, rc.y >= 32), -1, rc.y < 0);
    let oz = select(select(0, 1, rc.z >= 32), -1, rc.z < 0);
    let nb = b + vec3<i32>(ox, oy, oz);
    let orig = subvoxel.origin_mode.xyz;
    if (any(nb < orig) || any(nb >= orig + vec3<i32>(128, 128, 32))) {
        return SvCellSample(0u, payload_base, b, vec3<u32>(0u));
    }
    let entry = subvoxel_data[SUBVOXEL_DIR_BASE + svw_dir_idx(nb)];
    if (!svw_is_slot(entry)) {
        return SvCellSample(0u, payload_base, b, vec3<u32>(0u));
    }
    let n_payload = SUBVOXEL_POOL_BASE + (entry - 1u) * subvoxel.pool_info.x + SUBVOXEL_SLOT_HEADER_WORDS;
    let nc = vec3<u32>(
        u32(clamp(rc.x - ox * 32, 0, 31)),
        u32(clamp(rc.y - oy * 32, 0, 31)),
        u32(clamp(rc.z - oz * 32, 0, 31)),
    );
    return SvCellSample(svw_read_cell(n_payload, nc), n_payload, nb, nc);
}

// Classifies an occupied sub-voxel cell inside a brick: `0u` grass, `1u` canopy leaf fringe,
// `2u` hanging vine/willow strand.
fn svw_cell_kind(brick_meta: u32, nibble: u32, h_vox: f32, tag: u32) -> u32 {
    let kinds = brick_meta & 7u;
    if (kinds == 1u) {
        return 0u;
    }
    if (kinds == 2u) {
        return 1u;
    }
    if (kinds == 4u) {
        return 2u;
    }
    if (kinds == 6u) {
        return select(1u, 2u, tag >= 2u);
    }
    // Mixed with grass (`kinds == 3, 5, 7`).
    if (nibble == 0u || nibble == 15u || h_vox < 0.0) {
        if ((kinds & 4u) != 0u && ((kinds & 2u) == 0u || tag >= 2u || nibble == 15u || h_vox < 0.0)) {
            return 2u;
        }
        return 1u;
    }
    if ((kinds & 2u) != 0u && h_vox >= 5.5) {
        return 1u;
    }
    return 0u;
}

// Walks one occupied `2.5 cm` (`4x`) sub-brick slot along `o + d * t` for `t in [t_enter, t_exit]`:
// middle `4^3` macro-occupancy DDA (`20 cm` cells) skips empty air, descending into `8^3` fine
// 1-bit cells only for set macro bits (dilated by wind/push lean when active).
fn svw_march_brick(
    slot: u32,
    b: vec3<i32>,
    o: vec3<f32>,
    d: vec3<f32>,
    inv: vec3<f32>,
    t_enter: f32,
    t_exit: f32,
    enter_axis: i32,
) -> SvHit {
    var miss = SvHit(false, BIG, vec3<f32>(0.0), vec3<f32>(0.0, 0.0, 1.0), 0u, 0u, vec3<i32>(0), -1);
    let slot_words = subvoxel.pool_info.x;
    let slot_base = SUBVOXEL_POOL_BASE + slot * slot_words;
    let macro_lo = subvoxel_data[slot_base + 0u];
    let macro_hi = subvoxel_data[slot_base + 1u];
    if ((macro_lo | macro_hi) == 0u) {
        return miss;
    }
    let mat_word = subvoxel_data[slot_base + 2u];
    let grass_mat = mat_word & 0xFFFFu;
    let leaf_mat = mat_word >> 16u;
    let brick_meta = subvoxel_data[slot_base + 3u];
    let vine_mat = brick_meta >> 16u;
    let has_grass = (brick_meta & 1u) != 0u;
    let has_leaf = (brick_meta & 2u) != 0u;
    let has_vine = (brick_meta & 4u) != 0u;
    let vine_is_willow = (brick_meta & 8u) != 0u;
    let payload_base = slot_base + SUBVOXEL_SLOT_HEADER_WORDS;
    let b_org = vec3<f32>(b * 8);
    let up = d > vec3<f32>(0.0);
    let moving = d != vec3<f32>(0.0);
    let step_i = select(vec3<i32>(-1), vec3<i32>(1), up);

    let has_wind = subvoxel.wind_params.z > 0.0;
    let has_push = subvoxel.wind_time.w > 0.5 && has_grass;
    let dynamic_bend = has_wind || has_push;
    var w_base = vec2<f32>(0.0);
    var w_crown = vec2<f32>(0.0);
    var w_vine_base = vec2<f32>(0.0);
    var w_vine_ref = vec2<f32>(0.0);
    if (has_wind) {
        if (has_grass) {
            w_base = svw_wind_base(b_org.xy + 4.0, subvoxel.wind_time.y);
        }
        if (has_leaf) {
            w_crown = svw_crown_bough_disp(b_org + 4.0, subvoxel.wind_time.y);
        }
        if (has_vine) {
            w_vine_base = svw_vine_base(b_org + 4.0, subvoxel.wind_time.y);
            w_vine_ref = svw_vine_scale(w_vine_base, 5.0);
        }
    }
    var p_brick = vec2<f32>(0.0);
    if (has_push) {
        p_brick = svw_sample_push(b_org.xy + 4.0);
    }
    var lean_sum = w_base + p_brick;
    if (has_leaf && dot(w_crown, w_crown) > dot(lean_sum, lean_sum)) {
        lean_sum = w_crown;
    }
    if (has_vine && dot(w_vine_ref, w_vine_ref) > dot(lean_sum, lean_sum)) {
        lean_sum = w_vine_ref;
    }
    let mx_back = select(select(0, -1, lean_sum.x > 0.12), 1, lean_sum.x < -0.12);
    let my_back = select(select(0, -1, lean_sum.y > 0.12), 1, lean_sum.y < -0.12);
    let vine_lift_dilate = has_vine && dot(w_vine_ref, w_vine_ref) > 0.25;

    // Middle DDA: `4 x 4 x 4` macro-blocks of edge `2.0` world voxels.
    let p_m0 = (o + d * t_enter - b_org) * 0.5;
    var mc = clamp(vec3<i32>(floor(p_m0)), vec3<i32>(0), vec3<i32>(3));
    let m_bound = b_org + vec3<f32>(mc + select(vec3<i32>(0), vec3<i32>(1), up)) * 2.0;
    var t_max_m = select(vec3<f32>(BIG), (m_bound - o) * inv, moving);
    let t_delta_m = select(vec3<f32>(BIG), abs(2.0 * inv), moving);
    var t_m = t_enter;
    var m_axis = enter_axis;

    for (var m_step = 0; m_step < 12; m_step++) {
        if (t_m >= t_exit || any(mc < vec3<i32>(0)) || any(mc > vec3<i32>(3))) {
            break;
        }
        let mx_m = t_max_m.x <= t_max_m.y && t_max_m.x <= t_max_m.z;
        let my_m = !mx_m && t_max_m.y <= t_max_m.z;
        let t_next_m = select(select(t_max_m.z, t_max_m.y, my_m), t_max_m.x, mx_m);
        var has_m = svw_macro_bit(macro_lo, macro_hi, mc);
        if (!has_m && dynamic_bend) {
            has_m = svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(mx_back, 0, 0))
                || svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(0, my_back, 0))
                || svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(mx_back, my_back, 0))
                || (vine_lift_dilate && svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(0, 0, -1)))
                || (has_push && (
                    svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(-1, 0, 0))
                    || svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(1, 0, 0))
                    || svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(0, -1, 0))
                    || svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(0, 1, 0))
                    || svw_macro_bit(macro_lo, macro_hi, mc + vec3<i32>(0, 0, 1))
                ));
        }

        if (has_m) {
            let f_lo = mc * 8;
            let f_hi = f_lo + vec3<i32>(7);
            let t_f_end = min(t_next_m, t_exit);
            let p_f0 = (o + d * t_m - b_org) * 4.0;
            var fc = clamp(vec3<i32>(floor(p_f0)), f_lo, f_hi);
            let f_bound = b_org + vec3<f32>(fc + select(vec3<i32>(0), vec3<i32>(1), up)) * 0.25;
            var t_max_f = select(vec3<f32>(BIG), (f_bound - o) * inv, moving);
            let t_delta_f = select(vec3<f32>(BIG), abs(0.25 * inv), moving);
            var t_f = t_m;
            var f_axis = m_axis;
            // Hoist leaf-spray flutter once per 20 cm macro-block (zero trig in the fine loop).
            var leaf_shift = vec2<i32>(0);
            if (has_wind && has_leaf) {
                let m_ctr = b_org + vec3<f32>(mc) * 2.0 + 1.0;
                let l_disp = w_crown + svw_leaf_flutter(m_ctr, subvoxel.wind_time.y);
                leaf_shift = vec2<i32>(round(l_disp * 4.0));
            }
            let vine_up_x = i32(round(w_vine_ref.x));
            let vine_up_y = i32(round(w_vine_ref.y));

            for (var f_step = 0; f_step < 24; f_step++) {
                if (t_f >= t_f_end || any(fc < f_lo) || any(fc > f_hi)) {
                    break;
                }
                let lx = u32(fc.x) >> 2u;
                let ly = u32(fc.y) >> 2u;
                let nibble = svw_col_nibble(slot_base, lx, ly);
                let zb = i32(nibble) - 7;
                var val = 0u;
                var src_payload = payload_base;
                var src_b = b;
                var src_c = vec3<u32>(fc);
                let h_vox = (f32(fc.z) + 0.5) * 0.25 - f32(zb);
                if (!dynamic_bend) {
                    val = svw_read_cell(payload_base, src_c);
                } else {
                    let kinds = brick_meta & 7u;
                    let p_cell = b_org + (vec3<f32>(fc) + 0.5) * 0.25;
                    var samp = SvCellSample(0u, payload_base, b, vec3<u32>(fc));
                    if (kinds == 2u) {
                        let rc = vec3<i32>(fc.x - leaf_shift.x, fc.y - leaf_shift.y, fc.z);
                        samp = svw_sample_rest_cell(b, payload_base, rc);
                    } else if (kinds == 4u) {
                        var v_nib = nibble;
                        if (v_nib == 0u) {
                            let ulx = u32(clamp(i32(lx) - vine_up_x, 0, 7));
                            let uly = u32(clamp(i32(ly) - vine_up_y, 0, 7));
                            v_nib = svw_col_nibble(slot_base, ulx, uly);
                        }
                        let anchor_z = select(b.z * 8 + i32(v_nib), b.z * 8 + 8, v_nib == 0u);
                        let drop_vox = max(f32(anchor_z) - p_cell.z - 0.125, 0.0);
                        let v_disp = svw_vine_scale(w_vine_base, drop_vox);
                        let lift = min(0.08 * dot(v_disp, v_disp), 0.75);
                        let rc = vec3<i32>(
                            fc.x - i32(round(v_disp.x * 4.0)),
                            fc.y - i32(round(v_disp.y * 4.0)),
                            fc.z - i32(round(lift * 4.0)),
                        );
                        samp = svw_sample_rest_cell(b, payload_base, rc);
                    } else {
                        var rc = fc;
                        if (has_grass && nibble != 0u && nibble != 15u && h_vox > 0.0) {
                            let h_norm = clamp(h_vox / 5.0, 0.0, 1.2);
                            let flex = h_norm * h_norm;
                            var p_xy = vec2<f32>(0.0);
                            if (has_push) {
                                p_xy = svw_sample_push(p_cell.xy);
                            }
                            var disp = w_base * flex + p_xy * clamp(h_vox / 3.2, 0.0, 1.25);
                            let dlen = length(disp);
                            if (dlen > 1.85) {
                                disp *= 1.85 / dlen;
                            }
                            let droop = min(
                                0.12 * dot(disp, disp) + 0.40 * length(p_xy) * clamp(h_vox / 3.0, 0.0, 1.2),
                                1.5,
                            );
                            rc = vec3<i32>(
                                fc.x - i32(round(disp.x * 4.0)),
                                fc.y - i32(round(disp.y * 4.0)),
                                fc.z + i32(round(droop * 4.0)),
                            );
                            samp = svw_sample_rest_cell(b, payload_base, rc);
                        }
                        if (samp.occ == 0u && has_vine && has_wind) {
                            let v_nib = select(nibble, 0u, has_grass);
                            let anchor_z = select(b.z * 8 + i32(v_nib), b.z * 8 + 8, v_nib == 0u);
                            let drop_vox = max(f32(anchor_z) - p_cell.z - 0.125, 0.0);
                            let v_disp = svw_vine_scale(w_vine_base, drop_vox);
                            let lift = min(0.08 * dot(v_disp, v_disp), 0.75);
                            let vrc = vec3<i32>(
                                fc.x - i32(round(v_disp.x * 4.0)),
                                fc.y - i32(round(v_disp.y * 4.0)),
                                fc.z - i32(round(lift * 4.0)),
                            );
                            samp = svw_sample_rest_cell(b, payload_base, vrc);
                        }
                        if (samp.occ == 0u && has_leaf && has_wind) {
                            let lrc = vec3<i32>(fc.x - leaf_shift.x, fc.y - leaf_shift.y, fc.z);
                            samp = svw_sample_rest_cell(b, payload_base, lrc);
                        }
                    }
                    val = samp.occ;
                    src_payload = samp.payload;
                    src_b = samp.brick;
                    src_c = samp.cell;
                }

                if (val != 0u) {
                    let dist_m = t_f * params.voxel_size;
                    let tag = svw_read_col_tag(src_payload, src_c.x, src_c.y);
                    var kind = svw_cell_kind(brick_meta, nibble, h_vox, tag);
                    let hit_vox = src_b * 8 + vec3<i32>(src_c >> vec3<u32>(2u));
                    let hit_sub = vec3<i32>(src_c & vec3<u32>(3u));
                    var exact_leaf_mat = 0u;
                    if (kind == 0u && (brick_meta & 2u) != 0u && tag <= 1u) {
                        exact_leaf_mat = svw_host_leaf_mat(hit_vox, hit_sub);
                        if (exact_leaf_mat != 0u) {
                            kind = 1u;
                        }
                    }
                    var keep = false;
                    if (kind == 0u) {
                        if (dist_m < subvoxel.cam_radius.w) {
                            keep = true;
                            if (dist_m > subvoxel.taper.x) {
                                let taper = clamp(
                                    (subvoxel.cam_radius.w - dist_m) * subvoxel.taper.y,
                                    0.0,
                                    1.0,
                                );
                                keep = h_vox <= subvoxel.taper.z * taper;
                            }
                        }
                    } else if (kind == 1u) {
                        let r_fol = subvoxel.taper.w;
                        if (dist_m < r_fol) {
                            keep = true;
                            let t_start = max(r_fol - SVW_FOLIAGE_TAPER_M, 0.0);
                            if (dist_m > t_start) {
                                let taper = clamp((r_fol - dist_m) / SVW_FOLIAGE_TAPER_M, 0.0, 1.0);
                                let sub_i = vec3<i32>(src_c & vec3<u32>(3u));
                                let edge_d = min(
                                    min(min(sub_i.x, 3 - sub_i.x), min(sub_i.y, 3 - sub_i.y)),
                                    min(sub_i.z, 3 - sub_i.z),
                                );
                                keep = f32(edge_d) <= 1.5 * taper;
                            }
                        }
                    } else {
                        let r_vine = subvoxel.push_origin.w;
                        if (dist_m < r_vine) {
                            keep = true;
                            let t_start = max(r_vine - SVW_VINE_TAPER_M, 0.0);
                            if (dist_m > t_start) {
                                let taper = clamp((r_vine - dist_m) / SVW_VINE_TAPER_M, 0.0, 1.0);
                                let anchor_z = select(
                                    b.z * 8 + i32(nibble),
                                    b.z * 8 + 8,
                                    has_grass || nibble == 0u,
                                );
                                let drop_vox = max(f32(anchor_z) - (f32(b.z * 8) + (f32(fc.z) + 0.5) * 0.25), 0.0);
                                keep = drop_vox <= 10.0 * taper;
                            }
                        }
                    }
                    if (keep) {
                        let p_hit = o + d * t_f;
                        let n_hit = svw_face_normal(d, f_axis);
                        if (kind == 0u) {
                            let out_var = svw_grass_variant(src_payload, src_b, src_c, h_vox);
                            let host_vox = vec3<i32>(
                                b.x * 8 + i32(lx),
                                b.y * 8 + i32(ly),
                                b.z * 8 + zb - 1,
                            );
                            return SvHit(true, t_f, p_hit, n_hit, grass_mat, out_var, host_vox, 2);
                        } else if (kind == 1u) {
                            let is_tip = (tag & 1u) != 0u;
                            let out_var = select(12u, 13u, is_tip);
                            if (exact_leaf_mat == 0u) {
                                exact_leaf_mat = svw_host_leaf_mat(hit_vox, hit_sub);
                            }
                            let fallback_mat = select(leaf_mat, grass_mat, leaf_mat == 0u || leaf_mat == 0xFFFFu);
                            let out_mat = select(exact_leaf_mat, fallback_mat, exact_leaf_mat == 0u);
                            let host_vox = subvoxel_host_voxel(p_hit);
                            return SvHit(true, t_f, p_hit, n_hit, out_mat, out_var, host_vox, f_axis);
                        } else {
                            let is_tip = (tag & 1u) != 0u;
                            let out_var = select(
                                select(14u, 15u, is_tip),
                                select(12u, 13u, is_tip),
                                vine_is_willow,
                            );
                            let out_mat = select(
                                select(vine_mat, leaf_mat, vine_mat == 0u),
                                leaf_mat,
                                vine_is_willow && leaf_mat != 0u && leaf_mat != 0xFFFFu,
                            );
                            let host_vox = subvoxel_host_voxel(p_hit);
                            return SvHit(true, t_f, p_hit, n_hit, out_mat, out_var, host_vox, f_axis);
                        }
                    }
                }
                let fx = t_max_f.x <= t_max_f.y && t_max_f.x <= t_max_f.z;
                let fy = !fx && t_max_f.y <= t_max_f.z;
                let fmask = vec3<bool>(fx, fy, !fx && !fy);
                t_f = select(select(t_max_f.z, t_max_f.y, fy), t_max_f.x, fx);
                f_axis = select(select(2, 1, fy), 0, fx);
                fc += select(vec3<i32>(0), step_i, fmask);
                t_max_f += select(vec3<f32>(0.0), t_delta_f, fmask);
            }
        }

        let mmask = vec3<bool>(mx_m, my_m, !mx_m && !my_m);
        t_m = t_next_m;
        m_axis = select(select(2, 1, my_m), 0, mx_m);
        mc += select(vec3<i32>(0), step_i, mmask);
        t_max_m += select(vec3<f32>(0.0), t_delta_m, mmask);
    }
    return miss;
}

// Mid-range `(R_foliage, R]` continuous ray-shear walk over `10 cm` leaf voxels inside a
// `SVW_DIR_CROWN_MID` brick (`0` pool slots) so outer tree crowns sway smoothly with the same
// coherent bough phase as inner `2.5 cm` leaf fringes, fading monotonically to `0` at `R`.
// Keeps register footprint minimal by reusing `svw_voxel_mat` (fast-path air skip on 1-bit mask).
fn svw_march_crown_10cm(
    b: vec3<i32>,
    o: vec3<f32>,
    d: vec3<f32>,
    inv: vec3<f32>,
    t_enter: f32,
    t_exit: f32,
    enter_axis: i32,
) -> SvHit {
    var miss = SvHit(false, BIG, vec3<f32>(0.0), vec3<f32>(0.0, 0.0, 1.0), 0u, 0u, vec3<i32>(0), -1);
    let dist_m = t_enter * params.voxel_size;
    let r_fol = subvoxel.taper.w;
    let r_max = subvoxel.cam_radius.w;
    let fade = clamp((r_max - dist_m) / max(r_max - r_fol, 1.0), 0.0, 1.0);
    if (fade <= 0.02) {
        return miss;
    }
    let b_org = vec3<f32>(b * 8);
    let disp = svw_crown_bough_disp(b_org + 4.0, subvoxel.wind_time.y) * fade;
    if (dot(disp, disp) < 1e-4) {
        return miss;
    }
    let o_s = o - vec3<f32>(disp.x, disp.y, 0.0);
    let up = d > vec3<f32>(0.0);
    let moving = d != vec3<f32>(0.0);
    let step_i = select(vec3<i32>(-1), vec3<i32>(1), up);
    var vc = vec3<i32>(floor(o_s + d * t_enter));
    let v_bound = vec3<f32>(vc + select(vec3<i32>(0), vec3<i32>(1), up));
    var t_max_v = select(vec3<f32>(BIG), (v_bound - o_s) * inv, moving);
    let t_delta_v = select(vec3<f32>(BIG), abs(inv), moving);
    var t_v = t_enter;
    var v_axis = enter_axis;
    for (var step = 0; step < 16; step++) {
        if (t_v >= t_exit) {
            break;
        }
        let m = svw_voxel_mat(vc);
        if (m != 0u && (svw_mat_roles(m) & 6u) != 0u) {
            let p_hit = o + d * t_v;
            let n_hit = svw_face_normal(d, v_axis);
            return SvHit(true, t_v, p_hit, n_hit, m, 12u, vc, v_axis);
        }
        let vx = t_max_v.x <= t_max_v.y && t_max_v.x <= t_max_v.z;
        let vy = !vx && t_max_v.y <= t_max_v.z;
        let vmask = vec3<bool>(vx, vy, !vx && !vy);
        t_v = select(select(t_max_v.z, t_max_v.y, vy), t_max_v.x, vx);
        v_axis = select(select(2, 1, vy), 0, vx);
        vc += select(vec3<i32>(0), step_i, vmask);
        t_max_v += select(vec3<f32>(0.0), t_delta_v, vmask);
    }
    return miss;
}

// Primary-ray outer brick DDA over the toroidal `128 x 128 x 32` directory within `[0, min(t_limit, R)]`.
fn svw_march(o: vec3<f32>, d: vec3<f32>, t_limit: f32) -> SvHit {
    var miss = SvHit(false, BIG, vec3<f32>(0.0), vec3<f32>(0.0, 0.0, 1.0), 0u, 0u, vec3<i32>(0), -1);
    if ((subvoxel.origin_mode.w & 3) == 0) {
        return miss;
    }
    let vox_m = max(params.voxel_size, 1e-4);
    let r_vox = subvoxel.cam_radius.w / vox_m;
    let t_cap = min(t_limit, r_vox);
    if (t_cap <= 0.0) {
        return miss;
    }

    let orig = subvoxel.origin_mode.xyz;
    let dims = vec3<i32>(128, 128, 32);
    let bmin = vec3<f32>(orig * 8);
    let bmax = vec3<f32>((orig + dims) * 8);
    let moving = d != vec3<f32>(0.0);
    let inv = select(vec3<f32>(BIG), 1.0 / d, moving);
    let ta = (bmin - o) * inv;
    let tb = (bmax - o) * inv;
    let tmin = min(ta, tb);
    let tmax = max(ta, tb);
    let t0 = max(max(max(tmin.x, tmin.y), tmin.z), 0.0);
    let t1 = min(min(min(tmax.x, tmax.y), tmax.z), t_cap);
    if (t1 <= t0) {
        return miss;
    }

    let up = d > vec3<f32>(0.0);
    let step_i = select(vec3<i32>(-1), vec3<i32>(1), up);
    var b_axis = -1;
    if (t0 > 0.0) {
        b_axis = select(select(2, 1, tmin.y == t0), 0, tmin.x == t0);
    }
    let p0 = o + d * t0;
    var b = clamp(vec3<i32>(floor(p0 * 0.125)), orig, orig + dims - vec3<i32>(1));
    let b_bound = vec3<f32>(b + select(vec3<i32>(0), vec3<i32>(1), up)) * 8.0;
    var t_max_b = select(vec3<f32>(BIG), (b_bound - o) * inv, moving);
    let t_delta_b = select(vec3<f32>(BIG), abs(8.0 * inv), moving);
    var t_b = t0;

    for (var step = 0; step < 128; step++) {
        if (t_b >= t1 || any(b < orig) || any(b >= orig + dims)) {
            break;
        }
        let bx = t_max_b.x <= t_max_b.y && t_max_b.x <= t_max_b.z;
        let by = !bx && t_max_b.y <= t_max_b.z;
        let t_next_b = select(select(t_max_b.z, t_max_b.y, by), t_max_b.x, bx);

        let entry = subvoxel_data[SUBVOXEL_DIR_BASE + svw_dir_idx(b)];
        if (svw_is_slot(entry)) {
            let h = svw_march_brick(entry - 1u, b, o, d, inv, t_b, min(t_next_b, t1), b_axis);
            if (h.found) {
                return h;
            }
        } else if (entry == SVW_DIR_CROWN_MID && subvoxel.wind_params.z > 0.0) {
            let h = svw_march_crown_10cm(b, o, d, inv, t_b, min(t_next_b, t1), b_axis);
            if (h.found) {
                return h;
            }
        }

        let bmask = vec3<bool>(bx, by, !bx && !by);
        t_b = t_next_b;
        b_axis = select(select(2, 1, by), 0, bx);
        b += select(vec3<i32>(0), step_i, bmask);
        t_max_b += select(vec3<f32>(0.0), t_delta_b, bmask);
    }
    return miss;
}
