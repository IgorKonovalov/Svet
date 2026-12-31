// What every pass of the frame shares: the views and `Params`, group 0's bindings, the
// flag bits, the pixel and view helpers, the lamp, rand, the exposure and luminance, and the
// emission scale. A pass's source joins this and the modules it uses (`frame/compose.rs`).
//
// Bindings, group 0 (every pass of the frame):
//   0  uniform  params         views, mirror window, light, target size, flags (bit 0: shadow ray,
//                              bit 1: occupancy masks, bits 2..4: normal mode,
//                              bits 5..8: view, bit 9: skip empty cells larger than a voxel,
//                              bit 10: cutaway), the lighting flags and
//                              exposure
//   1  storage  brick_pool0    shard 0 of the pool: [unit][16 x u32], 64-byte units; unit u is
//                              unit u % units_per_shard of shard u / units_per_shard; 7, 8 and
//                              9 are shards 1 to 3. A Full brick's slot is a run of units
//                              (gpu_world.rs): unit 0 its opaque mask, bit i % 32 of word
//                              i / 32 set when voxel i (x + 8 y + 64 z) is neither air nor
//                              TRANSLUCENT; unit 1 its header (words 0..8 the palette, 16 u16
//                              ascending; words 8, 9 the translucent 2^3 block bits, bit
//                              bx + 4 by + 16 bz); then 0, 1, 2 or 4 bit planes in the mask's
//                              layout (plane k is bit k of a voxel's palette index), or for
//                              class 5 (Wide) 16 units of u16 ids, voxel i in half i % 2 of
//                              word i / 2; then, for a planar brick holding a TRANSLUCENT
//                              voxel, one unit of its translucent voxels
//   2  storage  chunk_records  [record][528 x u32]: 16 words of brick bits (bit b of word
//                              b / 32 set when entry b is not uniform air), then 512 brick
//                              entries. Entry bit 31 set: the slot's first unit in bits 0..26
//                              and its class in bits 26..29 (1 to 4: 0, 1, 2 or 4 planes; 5:
//                              Wide); clear: the uniform material in bits 0..16; bit 29 set
//                              either way when the brick holds a TRANSLUCENT voxel
//   3  storage  chunk_table    [wrapped chunk]u32 record index in bits 0..29, bit 29 set when
//                              the record's brick bits are all clear, bit 30 set for a LOD
//                              record (entries 0..64 mip level 1, 64..72 level 2, 72 level 3);
//                              0xFFFFFFFF when absent; past the near window's entries the
//                              clip levels' (far_field.wgsl), then a level tile's absent
//                              mark per clip chunk column (key_horizon.wgsl)
//   4  storage  materials      [id][4 x vec4]: albedo rgb + roughness, emission rgb + flag bits,
//                              metallic + ior + opacity + wave_scale,
//                              absorption_m rgb + scattering_m (ADR-0125, ADR-0029, ADR-0128)
//   7  storage  brick_pool1    pool shard 1
//   8  storage  brick_pool2    pool shard 2
//   9  storage  brick_pool3    pool shard 3
//  10  storage  light_samples  [sample]vec4<i32>: an exposed emissive voxel's world coordinate,
//                              then its material (bits 0..16) and the faces it shows (bit
//                              16 + 2 k toward -k, the next toward +k); material 0 is a hole.
//                              Declared by light.wgsl
//  11  storage  emission_scale [material]f32, the frame's emission scale in the light the
//                              pixels sample, then EMISSION_ROWS more in the light the probe
//                              rays sample (`emission_base`), then EMISSION_ROWS style words,
//                              then the colour rows (color.wgsl), 16 words a material id up
//                              to the highest set
//  12  texture  blue_noise     128 x 128 r8unorm blue noise (void and cluster)
//  13  uniform  exposure_state the exposure state the last frame's exposure pass wrote
//                              (exposure.wgsl, ADR-0033): `exposure_now` and `exposure_ratio`

struct View {
    origin: vec3<f32>,
    tan_left: f32,
    right: vec3<f32>,
    tan_right: f32,
    up: vec3<f32>,
    tan_up: f32,
    fwd: vec3<f32>,
    tan_down: f32,
    rect: vec4<u32>,
    aspect: f32,
    // (L + R) / unit and L / unit, rounded once on the CPU.
    unit_scale: f32,
    unit_offset: f32,
    _pad0: f32,
    // The rays' sub-pixel offset in internal pixels (`View::jitter`).
    jitter: vec2<f32>,
    _pad1: vec2<f32>,
};

struct Params {
    views: array<View, 2>,
    view_count: u32,
    translucent_layers: u32,
    frame: u32,
    lighting: u32,
    window_min: vec3<i32>,
    // The mirror's voxel edge in metres (`GpuWorld::voxel_size`, ADR-0029, ADR-0131, Plan 0176 Phase 2).
    voxel_size: f32,
    window_size: vec3<i32>,
    window_min_mod: u32,
    size: vec2<u32>,
    // Lighting::light_floor; the passes read each slot's own (`Light.floor`).
    light_floor: f32,
    flags: u32,
    units_per_shard: u32,
    forced_level: u32,
    lod1_r2: i32,
    lod2_r2: i32,
    exposure: f32,
    // The colour drift's cell in voxels (color.wgsl).
    color_cell: f32,
    candidates: u32,
    // The slot of light_samples where the frame's candidate table starts (light.wgsl).
    light_table_base: u32,
    // Bit 0: the previous frame's hit buffer and history are valid; bits 16..32 the frames since
    // the view last changed, the jitter aside (`HISTORY_STILL_SHIFT`).
    history: u32,
    _pad5: u32,
    _pad6: u32,
    _pad7: u32,
    // The views of the previous frame, for reprojection.
    prev_views: array<View, 2>,
    lighting2: u32,
    // CPU-precomputed 16-tap open-sky fraction for view 0 (`composite.wgsl`, Plan 0190 Phase 2).
    open_cam_0: f32,
    // The size of the frame's image (FSR 2's output); `size` without the upscaler.
    output_size: vec2<u32>,
    // The face look's far shading normal (`LookSettings::far_normal`), in pixels per voxel:
    // `far_hi <= far_lo` is off.
    far_lo: f32,
    far_hi: f32,
    // CPU-precomputed 16-tap open-sky fraction for view 1 (`composite.wgsl`, Plan 0190 Phase 2).
    open_cam_1: f32,
    // FSR 2's tone pass's static dither (`Fsr2Settings::dither`, 1 on), 0 without FSR 2.
    dither: u32,
    // The chunk of view 0's origin (`Params::cam_chunk`), which the LOD walk measures from.
    cam_chunk_x: i32,
    cam_chunk_y: i32,
    cam_chunk_z: i32,
    _pad8: u32,
    // The colour grain's fade band in output pixels a voxel and its cells a voxel, then the
    // colour drift's second octave's cell in voxels (color.wgsl).
    grain_lo: f32,
    grain_hi: f32,
    grain_cells: f32,
    drift_octave_cell: f32,
    // The far field's dissolve (`FarField::seam_words`): level 1's start `s`, the band before
    // it where its cells turn in by their hash (hit.wgsl), the ramp past it where a far
    // record's light goes from the store's to the far estimate's (temporal.wgsl), voxels; 0 in
    // x is off.
    far_seam: vec4<f32>,
    // The key light's direction (`sky.key_dir`) and 1 in w while the sky has one, else 0: a far
    // record's lit value is read under it in the hit pass (far_field.wgsl).
    far_key: vec4<f32>,
    // Light store header (`BakeLink::pool_head`, Plan 0149 Phase 2): xyz = origin, w = cell shift.
    store_origin: vec4<i32>,
    // Light store window size in xyz, packed ShardLayout::shard_magic in w (Plan 0149 Phases 2-3).
    store_size: vec4<i32>,
    // The headlamp as the CPU builds it (`Params::lamp`); the shaders read `lights`.
    _lamp: array<vec4<u32>, 4>,
};

@group(0) @binding(0) var<uniform> params: Params;

// White-box reading hooks (`LightHooks` under `feature = "test-support"`): when
// `ENABLE_LIGHT_HOOKS` is `false` (default release builds), Naga constant-folds both functions
// to `false` with zero `params.lighting` / `params.lighting2` uniform branches (Plan 0220 Phase 3).
fn light_hook(mask: u32) -> bool {
    if (!ENABLE_LIGHT_HOOKS) {
        return false;
    }
    return (params.lighting & mask) != 0u;
}

fn light2_hook(mask: u32) -> bool {
    if (!ENABLE_LIGHT_HOOKS) {
        return false;
    }
    return (params.lighting2 & mask) != 0u;
}

// One analytic light (`Light` in frame/lights.rs, ADR-0044): position in voxels, radiance on
// the axis at one voxel, the cone's axis and cosines (cos_outer -1 or less: a point light),
// a linear colour and the LIGHT_ON, LIGHT_SHADOWS and LIGHT_BOUNCE flags.
struct Light {
    pos: vec3<f32>,
    intensity: f32,
    dir: vec3<f32>,
    cos_inner: f32,
    color: vec3<f32>,
    cos_outer: f32,
    flags: u32,
    // The slot's light floor (`Lighting::light_floor`; 0 for the headlamp's slot): it reaches
    // sqrt(intensity / floor) voxels, everywhere at 0 or less.
    floor: f32,
    _p1: u32,
    _p2: u32,
};

// The frame's list (`LightsUniform`): slots 0..count this frame, `lamp` 1 when slot 0 is the
// headlamp.
struct Lights {
    l: array<Light, MAX_LIGHTS>,
    count: u32,
    lamp: u32,
    _p0: u32,
    _p1: u32,
};

@group(0) @binding(14) var<uniform> lights: Lights;

@group(0) @binding(1) var<storage, read> brick_pool0: array<u32>;

@group(0) @binding(2) var<storage, read> chunk_records: array<u32>;

@group(0) @binding(3) var<storage, read> chunk_table: array<u32>;

@group(0) @binding(4) var<storage, read> materials: array<vec4<f32>>;

@group(0) @binding(7) var<storage, read> brick_pool1: array<u32>;

@group(0) @binding(8) var<storage, read> brick_pool2: array<u32>;

@group(0) @binding(9) var<storage, read> brick_pool3: array<u32>;

@group(0) @binding(11) var<storage, read> emission_scale: array<f32>;

@group(0) @binding(12) var blue_noise: texture_2d<f32>;

// The column map (`GpuWorld::column_map`): per COLUMN_CELL-voxel column of the window's
// footprint the highest opaque voxel's z among the resident chunks, COLUMN_NONE for none; a
// chunk column's COLUMN_CELLS^2 tile at its coordinate wrapped by the window size.
@group(0) @binding(19) var column_map: texture_2d<i32>;

// The far field (`frame/far_field.rs`'s `FarUniform`), which the hit pass reads for the clip
// levels' cells (far_field.wgsl) and the key light's horizon for their column tiles
// (key_horizon.wgsl).
struct FarField {
    // Clip levels drawn (0: no far field, up to 5), the level windows' edge W, and the table's
    // first level entry.
    levels: u32,
    window: i32,
    table_base: u32,
    // 1 while the coarsest level has an absent entry inside the far limit's ball
    // (`GpuWorld::far_absent`): the hit pass's haze walk (far_field.wgsl) runs only then.
    absent: u32,
    // Each level's window minimum in its own clip chunks (xyz) and packed mod3 in w.
    min1: vec4<i32>,
    min2: vec4<i32>,
    min3: vec4<i32>,
    min4: vec4<i32>,
    min5: vec4<i32>,
    // Where levels 1..=4 start along a ray (voxels from the camera).
    switch_t0: vec4<f32>,
    // [level 5 start, far_limit, 0.0, 0.0].
    switch_t1: vec4<f32>,
};

@group(0) @binding(20) var<uniform> far: FarField;

// The clip levels' column tiles (`GpuWorld::level_columns`): level k's in layer k - 1, per map
// cell of two level-k cells the highest opaque cell's top voxel's z (COLUMN_NONE for none), a
// clip chunk column's COLUMN_CELLS^2 tile at its coordinate wrapped by the level windows' edge;
// COLUMN_MIPS mips of maxima.
@group(0) @binding(21) var level_columns: texture_2d_array<i32>;

// The column map's texel for a column with no opaque voxel (`gpu_world::COLUMN_NONE`).
const COLUMN_NONE_I: i32 = -2147483647 - 1;

// A column texel's height: its top plus 1, -1e9 for a column with no opaque voxel.
fn column_height(top: i32) -> f32 {
    return select(f32(top) + 1.0, -1.0e9, top == COLUMN_NONE_I);
}

// Static sun-invariant prefiltered far normals (ADR-0122, `GpuWorld::sun_store`): per map cell
// of clip levels 1..=3 (level k in layer k - 1), and the two mips over level 3 (mips 0 and 1
// of binding 24, level 3's addressing shifted by 1 and 2), packed in rg32uint (`sun_term.wgsl`
// reads them, `far_sun.wgsl` writes them).
@group(0) @binding(22) var level_store: texture_2d_array<u32>;

@group(0) @binding(24) var level_store_mips: texture_2d<u32>;

// Level `k`'s (`1..=5`) window minimum in its own clip chunks.
fn clip_min(k: u32) -> vec3<i32> {
    switch k {
        case 1u: { return far.min1.xyz; }
        case 2u: { return far.min2.xyz; }
        case 3u: { return far.min3.xyz; }
        case 4u: { return far.min4.xyz; }
        default: { return far.min5.xyz; }
    }
}

// Start distance (voxels) of clip level `idx + 1` (`idx` in `0..5`).
fn far_switch_at(idx: u32) -> f32 {
    switch idx {
        case 0u: { return far.switch_t0.x; }
        case 1u: { return far.switch_t0.y; }
        case 2u: { return far.switch_t0.z; }
        case 3u: { return far.switch_t0.w; }
        default: { return far.switch_t1.x; }
    }
}

// Outer far-field distance limit in voxels (`switch_t[5]`).
fn far_limit_t() -> f32 {
    return far.switch_t1.y;
}

// Unpacks three 10-bit `min.rem_euclid(w)` coordinates packed on the CPU.
fn unpack_mod3(p: u32) -> vec3<i32> {
    return vec3<i32>(i32(p & 1023u), i32((p >> 10u) & 1023u), i32((p >> 20u) & 1023u));
}

fn window_min_mod() -> vec3<i32> {
    return unpack_mod3(params.window_min_mod);
}

fn clip_min_mod(k: u32) -> vec3<i32> {
    switch k {
        case 1u: { return unpack_mod3(u32(far.min1.w)); }
        case 2u: { return unpack_mod3(u32(far.min2.w)); }
        case 3u: { return unpack_mod3(u32(far.min3.w)); }
        case 4u: { return unpack_mod3(u32(far.min4.w)); }
        default: { return unpack_mod3(u32(far.min5.w)); }
    }
}

// Division-free wrapped chunk coordinate for `rel = chunk - min` in `[0, w)`.
fn wrap_rel3(rel: vec3<i32>, min_mod: vec3<i32>, w: vec3<i32>) -> vec3<i32> {
    let s = rel + min_mod;
    return select(s, s - w, s >= w);
}

fn wrap_rel2(rel: vec2<i32>, min_mod: vec2<i32>, w: vec2<i32>) -> vec2<i32> {
    let s = rel + min_mod;
    return select(s, s - w, s >= w);
}


// `ExposureState` in exposure.rs: the exposure this frame uses in auto (`current`) and the one
// the last frame used (`previous`), then the adapted and metered levels, a counter and flags.
struct ExposureState {
    current: f32,
    previous: f32,
    adapted_log2: f32,
    metered_log2: f32,
    frame: u32,
    flags: u32,
    // The exposure pass's metered share of sky (`ExposureState::sky`); no frame pass reads it.
    sky: f32,
};

@group(0) @binding(13) var<uniform> exposure_state: ExposureState;

const BIG: f32 = 3.0e38;

// Params.flags bits: the prelude's FLAG_SHADOWS, FLAG_MASKS, FLAG_SKIPS, FLAG_CUTAWAY,
// FLAG_COLOR_SPECKLE, FLAG_COLOR_DRIFT, FLAG_COLOR_RAMP and FLAG_COLOR_GRAIN (color.wgsl),
// FLAG_FAR_LEVELS and FLAG_ANY_MARKS (composite.wgsl), the normal mode at
// NORMAL_SHIFT and the view at VIEW_SHIFT.
const VIEW_BITS: u32 = 7u;

// Normal modes (flags bits 2..4) and views (flags bits 5..8).
const NORMAL_FACE: u32 = 0u;
const NORMAL_GRADIENT27: u32 = 1u;
const VIEW_SHADED: u32 = 0u;
const VIEW_NORMALS: u32 = 1u;
const VIEW_HITMASK: u32 = 2u;
const VIEW_STEPS: u32 = 3u;
const VIEW_ALBEDO: u32 = 4u;

// Params.lighting bits are the prelude's LIGHTING_* (frame/settings.rs). Among them:
// LIGHTING_AUTO_EXPOSURE, the exposure is automatic (this frame's is the state's `current`, not
// `params.exposure`).

const PI: f32 = 3.14159265358979;

// True in the lane of axis `k`. A component store through a runtime index (`v[k] = x`) is
// not addressable under FXC, the D3D12 HLSL compiler, so writes go through
// `select(v, vec3(x), axis_mask(k))` instead; reads through a runtime index are fine.
fn axis_mask(k: i32) -> vec3<bool> {
    return vec3<i32>(0, 1, 2) == vec3<i32>(k);
}

// `c` (each channel in 0..65408) as an rgb9e5 word: 9-bit mantissas over a shared exponent,
// red in the low bits, the exponent (bias 15) in the top five; `bake::rgb9e5_pack`'s rounding.
fn t9e5_pack(c: vec3<f32>) -> u32 {
    let v = clamp(c, vec3<f32>(0.0), vec3<f32>(65408.0));
    let top = max(v.x, max(v.y, v.z));
    if (top <= 0.0) {
        return 0u;
    }
    let e2 = i32(bitcast<u32>(top) >> 23u) - 127;
    var e = max(e2, -16) + 1 + 15;
    var scale = exp2(f32(e - 24));
    if (floor(top / scale + 0.5) >= 512.0) {
        e += 1;
        scale *= 2.0;
    }
    let m = vec3<u32>(floor(v / scale + 0.5));
    return m.x | (m.y << 9u) | (m.z << 18u) | (u32(e) << 27u);
}

// The value of an rgb9e5 word (`t9e5_pack`).
fn t9e5_unpack(w: u32) -> vec3<f32> {
    let m = vec3<u32>(w & 511u, (w >> 9u) & 511u, (w >> 18u) & 511u);
    return vec3<f32>(m) * exp2(f32(i32(w >> 27u) - 24));
}

// ADR-0044's window `(1 - (d / r)^4)^2` for light `li` at squared distance `d2`, `r^2 =
// intensity / floor` at its slot's floor: 1 with no floor, 0 at and past the reach.
fn light_window(li: Light, d2: f32) -> f32 {
    if (li.floor <= 0.0) {
        return 1.0;
    }
    let x = d2 * li.floor / max(li.intensity, 1e-30);
    if (x >= 1.0) {
        return 0.0;
    }
    let q = 1.0 - x * x;
    return q * q;
}

// Whether `p` lies inside light `li`'s reach (always with no floor).
fn light_reaches(li: Light, p: vec3<f32>) -> bool {
    let to_light = li.pos - p;
    return li.floor <= 0.0 || dot(to_light, to_light) * li.floor < li.intensity;
}

// Light `li`'s cone at `p`, `l` the unit vector toward it: 1 for a point light.
fn light_cone(li: Light, l: vec3<f32>) -> f32 {
    if (li.cos_outer <= -1.0) {
        return 1.0;
    }
    return smoothstep(li.cos_outer, li.cos_inner, dot(-l, li.dir));
}

// Light `li`'s `intensity * cone / dist^2` times the window at `p`, before any surface term
// and the shadow ray; 0 when it is off or `p` is out of its reach.
fn light_at(li: Light, p: vec3<f32>) -> f32 {
    if ((li.flags & LIGHT_ON) == 0u) {
        return 0.0;
    }
    let to_light = li.pos - p;
    let dist2 = max(dot(to_light, to_light), 1e-4);
    let w = light_window(li, dist2);
    if (w <= 0.0) {
        return 0.0;
    }
    let l = to_light * inverseSqrt(dist2);
    // At no floor `w` is 1 and the product is the headlamp's arithmetic before the list.
    return li.intensity * light_cone(li, l) / dist2 * w;
}

// Light `li`'s `intensity * cone * max(n.l, 0) / dist^2` times the window at `p`, normal `n`,
// without the shadow ray (light.wgsl's `light_lit` adds it); 0 when it is off or `p` is out
// of its reach.
fn light_term(li: Light, p: vec3<f32>, n: vec3<f32>) -> f32 {
    if ((li.flags & LIGHT_ON) == 0u) {
        return 0.0;
    }
    let to_light = li.pos - p;
    let dist2 = max(dot(to_light, to_light), 1e-4);
    let w = light_window(li, dist2);
    if (w <= 0.0) {
        return 0.0;
    }
    let l = to_light * inverseSqrt(dist2);
    return li.intensity * light_cone(li, l) * max(dot(n, l), 0.0) / dist2 * w;
}

// The weight a light's colour gives its term in a luminance sum: exactly 1 for white.
fn color_weight(c: vec3<f32>) -> f32 {
    return select(luminance(c), 1.0, all(c == vec3<f32>(1.0)));
}

// The list's unshadowed irradiance on a glass face at `p`, normal `n`, rgb: each light's `PI *
// light_at` times `max(n.l, 0)` times its colour.
fn lights_on_glass(p: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    var sum = vec3<f32>(0.0);
    for (var i = 0u; i < lights.count; i++) {
        let li = lights.l[i];
        sum += PI * light_term(li, p, n) * li.color;
    }
    return sum;
}

fn normal_mode() -> u32 {
    return (params.flags >> NORMAL_SHIFT) & 3u;
}

fn view_mode() -> u32 {
    return (params.flags >> VIEW_SHIFT) & VIEW_BITS;
}

// The cutaway view's miss colour, linear: a flat grey-blue the rooms read against.
const CUTAWAY_SKY: vec3<f32> = vec3<f32>(0.30, 0.38, 0.50);

// Whether pixel `q` lies in the frame.
fn in_frame(q: vec2<i32>) -> bool {
    return all(q >= vec2<i32>(0)) && all(q < vec2<i32>(params.size));
}

// The ray of one pixel.
struct Ray {
    o: vec3<f32>,
    d: vec3<f32>,
};

// The index of the first view whose rectangle holds pixel `px`, 0 when none does.
fn view_of(px: vec2<u32>) -> u32 {
    for (var i = 0u; i < min(params.view_count, MAX_VIEWS); i++) {
        let r = params.views[i].rect;
        if (all(px >= r.xy) && all(px < r.xy + r.zw)) {
            return i;
        }
    }
    return 0u;
}

// The primary ray of pixel `px` through the centre of the pixel moved by the view's jitter
// (zero: the centre itself, bit for bit), in its view. Horizontal
// tangents are taken in units of `unit = hv aspect` (hv the mean vertical tangent): with
// `u = (px - x + 0.5) / w`, `x = ((u (L + R) / unit - L / unit) hv) aspect`, the two ratios
// rounded on the CPU (`View::unit_scale`, `unit_offset`). A symmetric
// view of `View::of_camera` has the factors 2 and 1 exactly, so it rounds as
// `((2 u - 1) tan) aspect`; two views of one aspect whose rectangles cover the same pixels of
// the same frustum (a view and its left half over half the pixels) take bit-identical rays.
fn pixel_ray(px: vec2<u32>) -> Ray {
    return pixel_ray_offset(px, params.views[view_of(px)].jitter);
}

// The primary ray of pixel `px` through the centre of the pixel moved by `off` internal pixels:
// `pixel_ray` with the view's jitter, the pixel's own centre with zero.
fn pixel_ray_offset(px: vec2<u32>, off: vec2<f32>) -> Ray {
    let v = params.views[view_of(px)];
    let u = (vec2<f32>(px - v.rect.xy) + 0.5 + off) / vec2<f32>(v.rect.zw);
    let hv = (v.tan_up + v.tan_down) * 0.5;
    let cv = (v.tan_up - v.tan_down) * 0.5;
    let nx = u.x * v.unit_scale - v.unit_offset;
    let ny = u.y * 2.0 - 1.0;
    let d = normalize(v.fwd + v.right * (nx * hv * v.aspect) - v.up * (ny * hv - cv));
    return Ray(v.origin, d);
}

// The bake's random numbers (bake.wgsl): `rand` reads `px` as a stream and a sample's index and
// hashes them with the dimension, with no blue noise and no frame.
override RAND_HASHED: bool = false;

// A 32-bit integer hash (Wellons' lowbias32).
fn hash_u32(x: u32) -> u32 {
    var h = x;
    h ^= h >> 16u;
    h *= 0x7feb352du;
    h ^= h >> 15u;
    h *= 0x846ca68bu;
    h ^= h >> 16u;
    return h;
}

// Random number `dim` of pixel `px` in this frame, in [0, 1). The blue-noise texel at `px`
// shifted by an offset hashed from `dim` (blue in space), plus a Weyl rotation by the frame
// times a per-dimension multiple of the golden ratio in 32-bit fixed point (low-discrepancy
// in time). A function of (pixel, frame, dim) alone, so a frame is deterministic on one
// adapter.
fn rand(px: vec2<u32>, dim: u32) -> f32 {
    if (RAND_HASHED) {
        return f32(hash_u32(px.x ^ hash_u32(px.y ^ (dim * 0x9E3779B9u))) >> 8u) / 16777216.0;
    }
    let h = hash_u32(dim * 0x9E3779B9u + 0x632BE5ABu);
    let at = (px + vec2<u32>(h & 127u, (h >> 7u) & 127u)) & vec2<u32>(127u);
    let texel = u32(textureLoad(blue_noise, vec2<i32>(at), 0).x * 255.0 + 0.5);
    let v = (texel << 24u) + params.frame * (0x9E3779B9u * (dim + 1u)) + ((h >> 14u) & 0xFFFFFFu);
    return f32(v >> 8u) / 16777216.0;
}

// The exposure this frame's passes use: the state's `current` in auto, else the manual
// `params.exposure`.
fn exposure_now() -> f32 {
    if ((params.lighting & LIGHTING_AUTO_EXPOSURE) != 0u) {
        return exposure_state.current;
    }
    return params.exposure;
}

// The ratio of this frame's exposure to the last frame's: a pass that reads a value an earlier
// frame stored pre-exposed multiplies it by this (its square for a second moment).
fn exposure_ratio() -> f32 {
    return exposure_now() / max(exposure_state.previous, 1e-6);
}

// Every store into an rgba16float HDR target is at most this (ADR-0033), and a second moment is
// of a luminance at most MOMENT_LUM_MAX (its square, 65 025, stays finite in f16).
const HDR_MAX: f32 = 60000.0;

const MOMENT_LUM_MAX: f32 = 255.0;

fn luminance(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// Material ids the emission-scale buffer holds per half (`marcher::EMISSION_ROWS`).
const EMISSION_ROWS: u32 = 65536u;

// The half of the emission-scale buffer `emission_of` reads: 0 for the pixels' light,
// EMISSION_ROWS once an entry point (the probe trace) sets it for the probe rays' light.
var<private> emission_base: u32 = 0u;

// The bake's light (bake.wgsl) is at unit emission: `emission_of` leaves the scale out.
override EMISSION_UNIT: bool = false;

fn scrub_non_finite2(v: vec2<f32>) -> vec2<f32> {
    let non_fin = (bitcast<vec2<u32>>(v) & vec2<u32>(0x7F800000u)) == vec2<u32>(0x7F800000u);
    return select(v, vec2<f32>(0.0), non_fin);
}

fn scrub_non_finite3(v: vec3<f32>) -> vec3<f32> {
    let non_fin = (bitcast<vec3<u32>>(v) & vec3<u32>(0x7F800000u)) == vec3<u32>(0x7F800000u);
    return select(v, vec3<f32>(0.0), non_fin);
}

fn scrub_non_finite4(v: vec4<f32>) -> vec4<f32> {
    let non_fin = (bitcast<vec4<u32>>(v) & vec4<u32>(0x7F800000u)) == vec4<u32>(0x7F800000u);
    return select(v, vec4<f32>(0.0), non_fin);
}

fn material_in_bounds(m: u32) -> bool {
    return m * 4u + 3u < arrayLength(&materials);
}

// A material's emitted radiance under the frame's emission scale.
fn emission_of(m: u32) -> vec3<f32> {
    if (!material_in_bounds(m)) {
        return vec3<f32>(0.0);
    }
    if (EMISSION_UNIT) {
        return materials[m * 4u + 1u].xyz;
    }
    let scale_idx = emission_base + m;
    if (scale_idx >= arrayLength(&emission_scale)) {
        return materials[m * 4u + 1u].xyz;
    }
    return materials[m * 4u + 1u].xyz * emission_scale[scale_idx];
}

// Opacity-weighted per-decimetre (`0.10 m`) transmittance of a translucent row (ADR-0121,
// ADR-0131): scales optical density by `Material::opacity` (`materials[m * 4 + 2].z`), so
// low-opacity clear glass stays pale while high-opacity stained glass reaches rich saturated
// channel extinction.
fn glass_tint(albedo: vec3<f32>, opacity: f32) -> vec3<f32> {
    let c = clamp(albedo, vec3<f32>(0.02), vec3<f32>(0.98));
    let density = mix(0.25, 1.25, clamp(opacity, 0.0, 1.0));
    return pow(c, vec3<f32>(density));
}

fn material_glass_tint(m: u32) -> vec3<f32> {
    if (!material_in_bounds(m)) {
        return vec3<f32>(1.0);
    }
    return glass_tint(materials[m * 4u].xyz, materials[m * 4u + 2u].z);
}

// Liquid optical row accessors (ADR-0029): packed in the existing 16-float material row
// (`[2].y = ior`, `[2].w = wave_scale`, `[3].xyz = absorption_m`, `[3].w = scattering_m`).
fn is_liquid(m: u32) -> bool {
    if (!material_in_bounds(m)) {
        return false;
    }
    return (bitcast<u32>(materials[m * 4u + 1u].w) & MATERIAL_LIQUID) != 0u;
}

fn liquid_ior(m: u32) -> f32 {
    if (!material_in_bounds(m)) {
        return 1.0;
    }
    return max(materials[m * 4u + 2u].y, 1.0);
}

fn liquid_wave_scale(m: u32) -> f32 {
    if (!material_in_bounds(m)) {
        return 0.0;
    }
    return max(materials[m * 4u + 2u].w, 0.0);
}

fn liquid_absorption_m(m: u32) -> vec3<f32> {
    if (!material_in_bounds(m)) {
        return vec3<f32>(0.0);
    }
    return max(materials[m * 4u + 3u].xyz, vec3<f32>(0.0));
}

fn liquid_scattering_m(m: u32) -> f32 {
    if (!material_in_bounds(m)) {
        return 0.0;
    }
    return max(materials[m * 4u + 3u].w, 0.0);
}

// Surface roughness and metallic factor (ADR-0128), packed in `materials[m * 4 + 0].w` and
// `materials[m * 4 + 2].x`.
fn material_roughness(m: u32) -> f32 {
    if (!material_in_bounds(m)) {
        return 1.0;
    }
    return clamp(materials[m * 4u].w, 0.0, 1.0);
}

fn material_metallic(m: u32) -> f32 {
    if (!material_in_bounds(m)) {
        return 0.0;
    }
    return clamp(materials[m * 4u + 2u].x, 0.0, 1.0);
}

// Output pixels a voxel at distance `t` voxels spans across view `px`'s width: internal
// pixels times the upscaler's output-over-internal width ratio.
fn voxel_output_px(px: vec2<u32>, t: f32) -> f32 {
    let v = params.views[view_of(px)];
    let internal = f32(v.rect.z) / ((v.tan_left + v.tan_right) * max(t, 1e-3));
    return internal * f32(params.output_size.x) / f32(params.size.x);
}

// Pure matte dielectrics (`roughness == 1.0, metallic == 0.0`, the `Material::named` default)
// fade dielectric specular cleanly to 0 across `0.85..1.0` so matte Lambertian surfaces keep
// exact diffuse invariance while glossy dielectrics (`roughness <= 0.85`) and conductors
// (`metallic > 0`) receive full physical Fresnel response (ADR-0128).
fn dielectric_spec_weight(roughness: f32) -> f32 {
    return 1.0 - smoothstep(0.85, 1.0, roughness);
}

fn fresnel_schlick(f0: vec3<f32>, cos_theta: f32) -> vec3<f32> {
    let omc = clamp(1.0 - cos_theta, 0.0, 1.0);
    let omc2 = omc * omc;
    return f0 + (vec3<f32>(1.0) - f0) * (omc2 * omc2 * omc);
}

fn fresnel_schlick_rough(f0: vec3<f32>, cos_theta: f32, roughness: f32) -> vec3<f32> {
    let omc = clamp(1.0 - cos_theta, 0.0, 1.0);
    let omc2 = omc * omc;
    let f_max = max(vec3<f32>(1.0 - roughness), f0);
    return f0 + (f_max - f0) * (omc2 * omc2 * omc);
}

fn ggx_fresnel_micro(albedo: vec3<f32>, metallic: f32, roughness: f32, vdh: f32) -> vec3<f32> {
    let f0 = clamp(albedo, vec3<f32>(0.0), vec3<f32>(1.0));
    let w_d = dielectric_spec_weight(roughness);
    return metallic * fresnel_schlick(f0, vdh)
        + (1.0 - metallic) * w_d * fresnel_schlick(vec3<f32>(0.04), vdh);
}

fn ggx_fresnel_view(albedo: vec3<f32>, metallic: f32, roughness: f32, ndv: f32) -> vec3<f32> {
    let f0 = clamp(albedo, vec3<f32>(0.0), vec3<f32>(1.0));
    let w_d = dielectric_spec_weight(roughness);
    return metallic * fresnel_schlick_rough(f0, ndv, roughness)
        + (1.0 - metallic) * w_d * fresnel_schlick_rough(vec3<f32>(0.04), ndv, roughness);
}

// Screen-footprint NDF roughness filtering (Kaplanyan 2016, ADR-0128): combines geometric
// screen-space normal variance with sub-pixel voxel footprint variance so distant cube edges
// and `[2, 6]` smoothed normals widen their GGX lobe instead of sparkling under FSR 2 jitter.
fn ggx_alpha_eff(roughness: f32, normal_var: f32, vpx: f32) -> f32 {
    let sub_px = clamp((2.5 - vpx) / 2.0, 0.0, 1.0);
    let variance_px = normal_var + 0.16 * sub_px * sub_px;
    let r2 = roughness * roughness;
    return clamp(sqrt(r2 * r2 + variance_px), 0.04, 1.0);
}

// Analytic Trowbridge-Reitz GGX + height-correlated Smith visibility + Schlick Fresnel
// specular radiance for incident irradiance `e_ndl = E_perp * max(n.l, 0)` (ADR-0128).
fn ggx_radiance(
    n: vec3<f32>,
    v: vec3<f32>,
    l: vec3<f32>,
    albedo: vec3<f32>,
    metallic: f32,
    roughness: f32,
    alpha: f32,
    e_ndl: vec3<f32>,
) -> vec3<f32> {
    let ndl = dot(n, l);
    if (ndl <= 0.0) {
        return vec3<f32>(0.0);
    }
    let ndv = max(dot(n, v), 1e-4);
    let h_raw = v + l;
    let h_len2 = dot(h_raw, h_raw);
    if (h_len2 <= 1e-8) {
        return vec3<f32>(0.0);
    }
    let h = h_raw * inverseSqrt(h_len2);
    let ndh = max(dot(n, h), 0.0);
    let vdh = max(dot(v, h), 0.0);
    let a2 = alpha * alpha;
    let d_den = ndh * ndh * (a2 - 1.0) + 1.0;
    let d_ndf = a2 / (PI * max(d_den * d_den, 1e-8));
    let vis_v = ndl * sqrt(ndv * ndv * (1.0 - a2) + a2);
    let vis_l = ndv * sqrt(ndl * ndl * (1.0 - a2) + a2);
    let vis = 0.5 / max(vis_v + vis_l, 1e-5);
    let f = ggx_fresnel_micro(albedo, metallic, roughness, vdh);
    return (d_ndf * vis) * f * e_ndl;
}

// Physical voxel edge in decimetres (`voxel_size / 0.10`); equals `1.0` bit-for-bit at `0.10 m`
// (ADR-0131, Plan 0176 Phase 2).
fn glass_dm_per_voxel() -> f32 {
    let v = select(0.10, params.voxel_size, params.voxel_size > 0.0);
    return v / 0.10;
}

// Voxel path cap for `params.translucent_layers` decimetres (`layers * (0.10 / voxel_size)`);
// equals `f32(params.translucent_layers)` bit-for-bit at `0.10 m` (ADR-0131, Plan 0176 Phase 2).
fn glass_path_cap() -> f32 {
    let v = select(0.10, params.voxel_size, params.voxel_size > 0.0);
    return f32(params.translucent_layers) * (0.10 / v);
}

// The light pass's visibility sample's b (shade.wgsl's `vis_out`) where the key light falls on
// a face whose visibility the temporal pass's far estimate answers with no ray (ADR-0079):
// under one half, which no tap that pools the key light's ray (atrous.wgsl) takes for a cast
// one; 1 where the ray was cast. The temporal pass tells the two apart at its double.
const KEY_FROM_STORE: f32 = 0.25;
// The same where the light pass also read the near cover source (`key_cover_near`,
// sky_light.wgsl): its value, the far estimate's near answer, is the sample's g. Between
// KEY_FROM_STORE and its double, so the temporal pass takes it for no cast ray.
const KEY_COVER: f32 = 0.375;
// The same where the light pass's entity-only walk toward the key light (ADR-0117,
// sky_light.wgsl's `entity_sun_factor`) found the entities take a share: the share left, under
// 1, is the sample's g and multiplies the far estimate the temporal pass shows. Over half of
// KEY_FROM_STORE (the key light falls) and under it by more than a step of the 8-bit target.
const KEY_ENTITY: f32 = 0.1875;
// What the temporal pass adds to the moments' w at a pixel that cast no ray this frame
// (temporal.wgsl `passes_filter`): its light is stored or a long mean, so it passes around the
// a-trous filter whole and is no tap of it (ADR-0113). The filter takes a w over KIND_PASSES -
// 0.5 for this mark and leaves such a pixel before it compares the kind under it against 0.5
// or 1.5.
const KIND_PASSES: f32 = 4.0;
