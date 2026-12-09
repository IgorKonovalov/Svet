// The far field's raster pass (ADR-0095): the clip levels' exposed faces as quads, drawn into
// a depth target, the face's plane and the hit record the hit pass adopts where its near march
// ends without a hit (far_field.wgsl's `far_raster_hit`). One draw per clip chunk drawn, its
// index the instance; six vertices a quad, read from the quad pool by the vertex index.
//
// Bindings, group 0:
//   0  uniform  raster   the projection of view 0 under the frame's jitter, the camera, the
//                        level starts and ends (`frame/far_field.rs`'s `RasterUniform`)
//   1  storage  quads    two words a quad: x, y, z (6 bits each, cells in the chunk), the face
//                        (3 bits, axis times 2 plus 1 facing +), the width less 1 (6 bits); the
//                        material (16 bits) and the height less 1 (6 bits)
//   2  storage  chunks   a clip chunk's minimum voxel in xyz and its level in w
//   3  storage  count    the fragments shaded, under COUNT_FRAGMENTS
//
// A quad spans `width` cells along the axis after its face's axis and `height` along the one
// after that, cyclically. Its triangles wind counter-clockwise seen from the side its face
// looks to (a `-` face's corners in the other order), and the pipeline culls back faces: a ray
// that leaves the near walk through a gap between the two levels' surfaces meets the next
// front face, never a face from inside the rock. The ring rule: a fragment of level `k` nearer
// than `switch_t[k - 1]` is discarded (the finer level's chunks cover it), and one at
// `end_t[k - 1]` or past it (the next level's start, or the far limit). Each level's start is
// its start less an overlap in its cells (`frame/far_field.rs`), so its surface reaches in
// front of the finer level's end (level 1's: the near walk's) wherever a cell of it stands in
// front of the finer surface there; the depth test keeps the nearer of the two.

struct Raster {
    // Rows of the clip transform over `p - origin` and 1: x, y, w; the depth is `near / w`.
    row_x: vec4<f32>,
    row_y: vec4<f32>,
    row_w: vec4<f32>,
    origin: vec4<f32>,
    // Where the raster draws levels 1, 2 and 3 from (voxels from the camera; each from its
    // start less the overlap), and the far limit.
    switch_t: vec4<f32>,
    // Where it draws them to: the next level's start, the last level's the far limit.
    end_t: vec4<f32>,
};

@group(0) @binding(0) var<uniform> raster: Raster;

@group(0) @binding(1) var<storage, read> quads: array<vec2<u32>>;

@group(0) @binding(2) var<storage, read> chunks: array<vec4<i32>>;

@group(0) @binding(3) var<storage, read_write> count: array<atomic<u32>>;

override COUNT_FRAGMENTS: bool = false;

// The depth of the near plane, one voxel.
const NEAR: f32 = 1.0;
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

@vertex
fn vs(@builtin(vertex_index) vi: u32, @builtin(instance_index) ci: u32) -> VOut {
    let q = quads[vi / 6u];
    let face = (q.x >> 18u) & 7u;
    // Counter-clockwise about +axis: seen from outside, a `+` face winds counter-clockwise;
    // a `-` face takes the same corners in the mirrored order.
    let corners = array<vec2<u32>, 6>(
        vec2<u32>(0u, 0u), vec2<u32>(1u, 0u), vec2<u32>(1u, 1u),
        vec2<u32>(0u, 0u), vec2<u32>(1u, 1u), vec2<u32>(0u, 1u),
    );
    let i = vi % 6u;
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
    out.pos = vec4<f32>(dot(raster.row_x, rel), dot(raster.row_y, rel), NEAR, dot(raster.row_w, rel));
    out.world = p;
    out.plane = p[axis];
    out.rec = FOUND_BIT | (q.y & 0xFFFFu) | (face << 16u) | (k << 19u);
    return out;
}

@fragment
fn fs(in: VOut) -> FOut {
    let k = (in.rec >> 19u) & 3u;
    let dist = length(in.world - raster.origin.xyz);
    if (dist < raster.switch_t[k - 1u] || dist >= raster.end_t[k - 1u]) {
        discard;
    }
    if (COUNT_FRAGMENTS) {
        atomicAdd(&count[0], 1u);
    }
    var out: FOut;
    out.plane = vec4<f32>(in.plane, 0.0, 0.0, 0.0);
    out.rec = vec4<u32>(in.rec, 0u, 0u, 0u);
    return out;
}
