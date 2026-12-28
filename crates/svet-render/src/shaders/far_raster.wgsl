// The far field's raster pass (ADR-0095), after the prelude (frame/compose.rs, ABSENT): the clip
// levels' exposed faces as quads, drawn into a depth target, the face's plane and the hit record
// the hit pass adopts where its near march ends without a hit (far_field.wgsl's `far_raster_hit`).
// Indexed draws over a shared `0 1 2 0 2 3` index buffer, each a joined run of a clip chunk's
// directions that can face the eye (or the whole chunk under `frame/far_field.rs`'s `WHOLE_UNDER`),
// its slot the instance; four vertices a quad, read from the quad pool by `vi / 4` under a base
// vertex of four times the run's first quad.
//
// Bindings, group 0:
//   0  uniform  raster   the projection of view 0 under the frame's jitter, the camera, the
//                        level starts and ends (`frame/far_field.rs`'s `RasterUniform`)
//   1  storage  quads    two words a quad: x, y, z (6 bits each, cells in the chunk), the face
//                        (3 bits, axis times 2 plus 1 facing +), the width less 1 (6 bits); the
//                        material (16 bits) and the height less 1 (6 bits)
//   2  storage  chunks   a clip chunk's minimum voxel in xyz and its level in w
//   3  storage  count    the fragments shaded, under COUNT_FRAGMENTS
//   4  storage  chunk_table  the mirror's chunk table, the levels' entries from far.table_base
//                        (both stages: a side quad's neighbour, a fragment's finer chunk)
//   5  uniform  far      the far uniform (common.wgsl's `FarField`): the level windows
//
// A quad spans `width` cells along the axis after its face's axis and `height` along the one
// after that, cyclically. Its triangles wind counter-clockwise seen from the side its face
// looks to (a `-` face's corners in the other order), and the pipeline culls back faces: a ray
// that leaves the near walk through a gap between the two levels' surfaces meets the next
// front face, never a face from inside the rock. The ring rule: a fragment of level `k` nearer
// than `switch_t[k - 1]` is discarded where the finer level's clip chunk under it is mirrored
// (its table entry present or uniform air), and drawn in its place where it is absent; one at
// `end_t[k - 1]` or past it (the next level's start, or the far limit) is discarded. Each level's start is
// its start less an overlap in its cells (`frame/far_field.rs`), so its surface reaches in
// front of the finer level's end (level 1's: the near walk's) wherever a cell of it stands in
// front of the finer surface there; the depth test keeps the nearer of the two.
//
// A side quad (its face looks out of its chunk from cell 0 or 63 on the face's axis) is
// collapsed in the vertex stage while the clip chunk it looks into, of its own level, is
// absent from the level's table or uniform solid (CLIP_UNIFORM_BIT without EMPTY_BIT, which
// marks a translucent material): the cut through the rock beside a clip
// chunk that has not arrived is never drawn, and a uniform solid chunk's six fixed quads
// (`gpu_world/far.rs`'s `uniform_quads`) show only toward cells or air.

struct Raster {
    // Rows of the clip transform over `p - origin` and 1: x, y, w; the depth is `RASTER_NEAR / w`.
    row_x: vec4<f32>,
    row_y: vec4<f32>,
    row_w: vec4<f32>,
    origin: vec4<f32>,
    // Where the raster draws levels 1..=5 from (voxels from the camera; each from its start
    // less the overlap), and the far limit in `switch_t1.y`.
    switch_t0: vec4<f32>,
    switch_t1: vec4<f32>,
    // Where it draws them to: the next level's start, the last level's the far limit.
    end_t0: vec4<f32>,
    end_t1: vec4<f32>,
    // Near mirror window minimum and size in `64^3` level-0 chunks (`xyz`), for atomic
    // level-1/coarser parent-hold inside `switch_t[0]` (Plan 0161 Phase 2).
    near_min: vec4<i32>,
    near_size: vec4<i32>,
};

@group(0) @binding(0) var<uniform> raster: Raster;

@group(0) @binding(1) var<storage, read> quads: array<vec2<u32>>;

@group(0) @binding(2) var<storage, read> chunks: array<vec4<i32>>;

@group(0) @binding(3) var<storage, read_write> count: array<atomic<u32>>;

@group(0) @binding(4) var<storage, read> chunk_table: array<u32>;

// common.wgsl's `FarField`, as `frame/far_field.rs`'s `FarUniform` writes it.
struct FarField {
    levels: u32,
    window: i32,
    table_base: u32,
    absent: u32,
    min1: vec4<i32>,
    min2: vec4<i32>,
    min3: vec4<i32>,
    min4: vec4<i32>,
    min5: vec4<i32>,
    switch_t0: vec4<f32>,
    switch_t1: vec4<f32>,
};

@group(0) @binding(5) var<uniform> far: FarField;

override COUNT_FRAGMENTS: bool = false;

// The depth of the near plane, one voxel.
const RASTER_NEAR: f32 = 1.0;
const FOUND_BIT: u32 = 0x80000000u;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) @interpolate(flat) plane: f32,
    @location(2) @interpolate(flat) rec: u32,
};

struct FOut {
    @location(0) plane: vec4<f32>,
    @location(1) rec: vec4<u32>,
};

struct FClipOut {
    @builtin(frag_depth) depth: f32,
    @location(0) plane: vec4<f32>,
    @location(1) rec: vec4<u32>,
};

// Level `k`'s (`1..=5`) window minimum in its own clip chunks.
fn level_min(k: u32) -> vec3<i32> {
    switch k {
        case 1u: { return far.min1.xyz; }
        case 2u: { return far.min2.xyz; }
        case 3u: { return far.min3.xyz; }
        case 4u: { return far.min4.xyz; }
        default: { return far.min5.xyz; }
    }
}

fn raster_unpack_mod3(p: u32) -> vec3<i32> {
    return vec3<i32>(i32(p & 1023u), i32((p >> 10u) & 1023u), i32((p >> 20u) & 1023u));
}

fn raster_wrap_rel3(rel: vec3<i32>, min_mod: vec3<i32>, w: vec3<i32>) -> vec3<i32> {
    let s = rel + min_mod;
    return select(s, s - w, s >= w);
}

fn level_min_mod(k: u32) -> vec3<i32> {
    switch k {
        case 1u: { return raster_unpack_mod3(u32(far.min1.w)); }
        case 2u: { return raster_unpack_mod3(u32(far.min2.w)); }
        case 3u: { return raster_unpack_mod3(u32(far.min3.w)); }
        case 4u: { return raster_unpack_mod3(u32(far.min4.w)); }
        default: { return raster_unpack_mod3(u32(far.min5.w)); }
    }
}

fn raster_far_switch_at(idx: u32) -> f32 {
    switch idx {
        case 0u: { return far.switch_t0.x; }
        case 1u: { return far.switch_t0.y; }
        case 2u: { return far.switch_t0.z; }
        case 3u: { return far.switch_t0.w; }
        default: { return far.switch_t1.x; }
    }
}

fn raster_switch_at(idx: u32) -> f32 {
    switch idx {
        case 0u: { return raster.switch_t0.x; }
        case 1u: { return raster.switch_t0.y; }
        case 2u: { return raster.switch_t0.z; }
        case 3u: { return raster.switch_t0.w; }
        default: { return raster.switch_t1.x; }
    }
}

fn raster_end_at(idx: u32) -> f32 {
    switch idx {
        case 0u: { return raster.end_t0.x; }
        case 1u: { return raster.end_t0.y; }
        case 2u: { return raster.end_t0.z; }
        case 3u: { return raster.end_t0.w; }
        default: { return raster.end_t1.x; }
    }
}

// Level `k`'s table entry of clip chunk `chunk`; ABSENT outside level `k`'s window.
fn clip_entry(k: u32, chunk: vec3<i32>) -> u32 {
    let rel = chunk - level_min(k);
    let w = far.window;
    if (any(rel < vec3<i32>(0)) || any(rel >= vec3<i32>(w))) {
        return ABSENT;
    }
    let wr = raster_wrap_rel3(rel, level_min_mod(k), vec3<i32>(w));
    return chunk_table[far.table_base + (k - 1u) * u32(w * w * w) + u32(wr.x + w * (wr.y + w * wr.z))];
}

@vertex
fn vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ci: u32) -> VOut {
    let q = quads[vi / 4u];
    let face = (q.x >> 18u) & 7u;
    // The shared index buffer draws corners 0 1 2 and 0 2 3: counter-clockwise about +axis,
    // so seen from outside a `+` face winds counter-clockwise; a `-` face takes the same
    // corners in the mirrored order.
    let corners = array<vec2<u32>, 4>(
        vec2<u32>(0u, 0u), vec2<u32>(1u, 0u), vec2<u32>(1u, 1u), vec2<u32>(0u, 1u),
    );
    let i = vi % 4u;
    let corner = select(corners[i].yx, corners[i], (face & 1u) == 1u);
    let ch = chunks[ci];
    let k = u32(ch.w);
    let axis = face / 2u;
    let u = (axis + 1u) % 3u;
    let v = (axis + 2u) % 3u;
    let w = ((q.x >> 21u) & 63u) + 1u;
    let h = ((q.y >> 16u) & 63u) + 1u;
    // Per-axis offsets by whole-vector selects: no store through a run-time component index.
    let lane = vec3<u32>(0u, 1u, 2u);
    let c = vec3<u32>(q.x & 63u, (q.x >> 6u) & 63u, (q.x >> 12u) & 63u)
        + select(vec3<u32>(0u), vec3<u32>(face & 1u), lane == vec3<u32>(axis))
        + select(vec3<u32>(0u), vec3<u32>(corner.x * w), lane == vec3<u32>(u))
        + select(vec3<u32>(0u), vec3<u32>(corner.y * h), lane == vec3<u32>(v));
    let p = vec3<f32>(ch.xyz + vec3<i32>(c << vec3<u32>(k)));
    let rel = vec4<f32>(p - raster.origin.xyz, 1.0);
    var out: VOut;
    out.pos = vec4<f32>(dot(raster.row_x, rel), dot(raster.row_y, rel), RASTER_NEAR, dot(raster.row_w, rel));
    out.world = p;
    out.plane = p[axis];
    out.rec = FOUND_BIT | (q.y & 0xFFFFu) | (face << 16u) | (k << 19u);
    // A side quad beside an absent or uniform solid clip chunk: every vertex at one point
    // outside the clip volume, so no fragment.
    let cell = vec3<u32>(q.x & 63u, (q.x >> 6u) & 63u, (q.x >> 12u) & 63u);
    let along = dot(cell, vec3<u32>(lane == vec3<u32>(axis)));
    let plus = (face & 1u) == 1u;
    if (along == select(0u, 63u, plus)) {
        let step = select(vec3<i32>(0), vec3<i32>(select(-1, 1, plus)), lane == vec3<u32>(axis));
        let e = clip_entry(k, (ch.xyz >> vec3<u32>(6u + k)) + step);
        if (e == ABSENT || ((e & CLIP_UNIFORM_BIT) != 0u && (e & EMPTY_BIT) == 0u)) {
            out.pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        }
    }
    return out;
}

// Whether level `k`'s clip chunk holding voxel point `p` has its table entry written (present
// or uniform air); false outside level `k`'s window.
fn clip_mirrored(k: u32, p: vec3<f32>) -> bool {
    return clip_entry(k, vec3<i32>(floor(p / f32(64u << k)))) != ABSENT;
}

// Whether level-0 near chunk `chunk` (`64^3` voxels) is mirrored in the near chunk table
// (`chunk_table[0..table_base]`); false when ABSENT or outside the near mirror window.
fn near_chunk_mirrored(chunk: vec3<i32>) -> bool {
    let rel = chunk - raster.near_min.xyz;
    let w = raster.near_size.xyz;
    if (any(rel < vec3<i32>(0)) || any(rel >= w)) {
        return false;
    }
    let wr = raster_wrap_rel3(rel, raster_unpack_mod3(u32(raster.near_min.w)), w);
    return chunk_table[u32(wr.x + w.x * (wr.y + w.y * wr.z))] != ABSENT;
}

// Deterministic integer hash of a 3D world-space clip cell coordinate in `[0, 1)`, matching
// `far_field.wgsl::far_cell_hash` so inter-level cell dissolves stay world-locked under jitter.
fn raster_hash_u32(v_in: u32) -> u32 {
    var x = v_in;
    x ^= x >> 16u;
    x *= 0x7feb352du;
    x ^= x >> 15u;
    x *= 0x846ca68bu;
    x ^= x >> 16u;
    return x;
}

fn raster_cell_hash(c: vec3<i32>) -> f32 {
    let u = bitcast<vec3<u32>>(c);
    return f32(raster_hash_u32(u.x ^ raster_hash_u32(u.y ^ raster_hash_u32(u.z))) >> 8u) / 16777216.0;
}

// Dissolve band width (voxels) between clip level `hi_k - 1` and `hi_k` (`hi_k` in `2..=5`).
fn raster_dissolve_band(hi_k: u32) -> f32 {
    let band = raster.origin.w;
    if (band <= 0.0 || hi_k < 2u || hi_k > far.levels) {
        return 0.0;
    }
    let scale = 1.5 * f32(1u << (hi_k - 2u));
    let span = max(raster_far_switch_at(hi_k - 1u) - raster_far_switch_at(hi_k - 2u), 0.0);
    return min(scale * band, 0.25 * span);
}

fn shade_fragment(in: VOut) -> FOut {
    if (COUNT_FRAGMENTS) {
        atomicAdd(&count[0], 1u);
    }
    var out: FOut;
    out.plane = vec4<f32>(in.plane, 0.0, 0.0, 0.0);
    out.rec = vec4<u32>(in.rec, 0u, 0u, 0u);
    return out;
}

// Ring-interior fragment entry point: every fragment lies strictly inside
// `[switch_t[k - 1], end_t[k - 1])` outside any dissolve band. No `discard` and no
// `@builtin(frag_depth)`, letting hardware Early-Z reject occluded fragments (Plan 0149 Phase 1).
@fragment
fn fs(in: VOut) -> FOut {
    return shade_fragment(in);
}

// Ring-boundary fragment entry point: clips against `[raster_switch_at(k - 1), raster_end_at(k - 1))`
// and dissolves across `raster_far_switch_at(1..=4)` by world-space coarser-cell hash.
@fragment
fn fs_clip(in: VOut) -> FClipOut {
    let k = (in.rec >> 19u) & 7u;
    let dist = length(in.world - raster.origin.xyz);
    if (dist >= raster_end_at(k - 1u)) {
        discard;
    }
    let face = (in.rec >> 16u) & 7u;
    let n = select(-1.0, 1.0, (face & 1u) == 1u);
    let inward = select(vec3<f32>(0.0), vec3<f32>(-n * f32(1u << (k - 1u))), vec3<u32>(0u, 1u, 2u) == vec3<u32>(face / 2u));
    let sample_p = in.world + inward;
    let span_vox = 64u << k;
    let border_plane = (bitcast<u32>(i32(in.plane)) & (span_vox - 1u)) == 0u;
    var cells_neighbor_side = false;
    if (border_plane) {
        let ne = clip_entry(k, vec3<i32>(floor((in.world - inward) / f32(span_vox))));
        cells_neighbor_side = ne != ABSENT && ne != EMPTY_BIT && (ne & CLIP_UNIFORM_BIT) == 0u;
    }
    var recess = 0.0;

    if (dist < raster_switch_at(k - 1u)) {
        // Inside the start, the finer level's chunk under the face (half a cell into the
        // solid side, off the chunk's boundary) covers it unless it has not arrived. For
        // level 1 (and coarser levels inside level 1's start), gate strictly on the `64^3`
        // level-0 chunk coordinate so mirrored level-0 chunks and held stand-in quads
        // partition space disjointly (Plan 0161 Phase 2).
        let chunk0 = vec3<i32>(floor(sample_p / 64.0));
        if (k == 1u) {
            if (near_chunk_mirrored(chunk0)) {
                discard;
            }
        } else if (clip_mirrored(k - 1u, sample_p)
            || (dist < raster.switch_t0.x && near_chunk_mirrored(chunk0))) {
            discard;
        }
    } else if (k >= 2u) {
        // World-space coarser-cell hash dissolve at the inner boundary of level `k` (`2..=5`)
        // across `[raster_switch_at(k - 1), raster_far_switch_at(k - 1))`: cells with `w > 0` and
        // `h < w` keep their true reverse-Z `in.pos.z`, while cells owned by level `k - 1`
        // (`w <= 0` or `h >= w`) stay alive as a recessed-depth standby fallback (`frag_depth`
        // pushed `4 * cell_hi` behind `in.pos.z` in reverse-Z) so stepped staircase rays that
        // cross into an adjacent discarded cell at level `k - 1` never punch sky pinholes.
        // Chunk-border side quads facing a `Cells` neighbor chunk recess by the same offset
        // across the transition margin so underground rock-cut faces cannot overtake recessed
        // front faces in the chunk ahead (Plan 0166).
        let b_in = raster_dissolve_band(k);
        let s_in = raster_far_switch_at(k - 1u);
        let cell_hi = f32(1u << k);
        if (b_in > 0.0 && dist < s_in) {
            let c_hi = vec3<i32>(floor(sample_p / cell_hi));
            let t_c = length((vec3<f32>(c_hi) + 0.5) * cell_hi - raster.origin.xyz);
            let w = (t_c - (s_in - b_in)) / b_in;
            if ((w <= 0.0 || raster_cell_hash(c_hi) >= w) && clip_mirrored(k - 1u, sample_p)) {
                recess = max(recess, 4.0 * cell_hi);
            }
        }
        if (b_in > 0.0 && cells_neighbor_side && dist < s_in + 8.0 * cell_hi) {
            recess = max(recess, 4.0 * cell_hi);
        }
    }

    if (k < far.levels) {
        // Matching outer dissolve of level `k` (`1..=4`) into level `k + 1`: discards the
        // exact complementary set of level `k + 1` cells (`h < w`) that level `k + 1` keeps,
        // and recesses chunk-border side quads facing a `Cells` neighbor chunk inside the
        // dissolve band so underground rock-cut faces cannot poke through discarded outer cells.
        let b_out = raster_dissolve_band(k + 1u);
        let s_out = raster_far_switch_at(k);
        let cell_hi = f32(1u << (k + 1u));
        if (b_out > 0.0 && dist >= s_out - b_out - cell_hi) {
            let c_hi = vec3<i32>(floor(sample_p / cell_hi));
            let t_c = length((vec3<f32>(c_hi) + 0.5) * cell_hi - raster.origin.xyz);
            let w = (t_c - (s_out - b_out)) / b_out;
            if (w > 0.0 && raster_cell_hash(c_hi) < w && clip_mirrored(k + 1u, sample_p)) {
                discard;
            }
        }
        if (b_out > 0.0 && cells_neighbor_side && dist >= s_out - b_out - 8.0 * cell_hi) {
            recess = max(recess, 4.0 * cell_hi);
        }
    }

    var frag_z = in.pos.z;
    if (recess > 0.0) {
        frag_z = RASTER_NEAR / (RASTER_NEAR / max(in.pos.z, 1e-9) + recess);
    }
    let shaded = shade_fragment(in);
    return FClipOut(frag_z, shaded.plane, shaded.rec);
}
