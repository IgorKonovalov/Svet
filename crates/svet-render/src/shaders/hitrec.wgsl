// The hit record a hit pass writes and the passes after it read: the octahedral normal, the
// record's unpacking and flags, the shadow ray's origin, reprojection, and the store's taps.

// Hit record flags.
const HIT_FOUND: u32 = 1u;

const HIT_TRANSLUCENT: u32 = 4u;

// A miss the far haze takes (far_field.wgsl's `far_haze_walk`): its ray crosses an absent entry
// of the coarsest level before its far hit or the far limit; set on a miss alone, the record
// otherwise 0. Under the horizon the composite shades it as the aerial volume at the far limit.
const HIT_HAZE: u32 = 2u;

const HIT_AXIS_SHIFT: u32 = 3u;

// An entity's voxel (entity.wgsl): no cube face (axis is -1), 12-bit instance record
// (11-bit slot + 1-bit generation, ADR-0127) split across bits 6..15 (low 10 bits) and
// bits 3..4 (upper 2 bits, `HIT_AXIS_SHIFT`).
const HIT_ENTITY: u32 = 32u;

const HIT_INSTANCE_SHIFT: u32 = 6u;

// A world hit's far field level (bits 7..9, 3 bits for L0..L5, far_field.wgsl): 0 near.
const HIT_LEVEL_SHIFT: u32 = 7u;

// World hit flags for optical liquids (ADR-0029, ADR-0142), valid only when `HIT_ENTITY == 0`:
// bit 10: primary ray bent by Snell refraction at a liquid surface;
// bit 11: hit lies beneath a liquid span.
const HIT_REFRACTED: u32 = 1024u;
const HIT_UNDER_LIQUID: u32 = 2048u;
// Cosmetic sub-voxel vegetation variant in bits 12..15 on world hits (`0` = none, `1..=5` =
// meadow grass root/mid/tip/tones, `6` = wildflower stalk, `7..=11` = 5-hue blossoms,
// `12..=13` = canopy leaf fringe inner/outer & mid-range crown sway, `14..=15` = hanging vine
// stem/tip, `ADR-0129`, `Plan 0174`).
const HIT_SUBVOXEL_SHIFT: u32 = 12u;
const HIT_SUBVOXEL_MASK: u32 = 15u;

// Per-pixel liquid record flags stored in the upper 16 bits of `liquid_rec.w` (ADR-0029).
const LIQ_PRESENT: u32 = 65536u;
const LIQ_SUBMERGED: u32 = 131072u;
const LIQ_TIR: u32 = 262144u;
const LIQ_FAR_WATER: u32 = 524288u;
const LIQ_FLOOR_FOUND: u32 = 1048576u;

// The store's words (`bake::Store`): three unused words, the window's origin and size in
// chunks, the flags, then a word per window chunk, its block's first word or 0. A block is 512
// directory words (a brick's offset from the block's start just past its record << 11; 0 none),
// then each surface brick's record.
// A block's summary record (`bake::SUMMARY_AT`): just past its 512-word directory.
const STORE_SUMMARY_AT: u32 = 512u;
// A block's fade words (`bake::FADE_AT`, ADR-0108): the shader frame its list was applied in
// plus one (0: no fade), the fade's shape (its frames in bits 0 to 4; STORE_FADE_VIS: the sky
// visibilities ride it), the first word of the block it fades from, of the same layout (0:
// none), and the missing-light chain's record (BRICK_WORDS words) a first block fades from,
// read where the shape holds frames and the from word is 0.
const STORE_FADE_AT: u32 = 523u;
const STORE_FADE_SHAPE: u32 = 524u;
const STORE_FADE_FROM: u32 = 525u;
const STORE_FADE_CHAIN: u32 = 526u;
const STORE_FADE_VIS: u32 = 32u;
const STORE_ORIGIN: u32 = 4u;
const STORE_SIZE: u32 = 8u;
// The prelude's STORE_FLAGS is the flags word (`bake::STORE_FLAGS`): bit 1, the records' cells
// are 4 voxels (eight a brick), else 8. A record is BRICK_WORDS a cell: six rgb9e5 direction
// values in face order, then `material | direction mask << 16`. STORE_TABLE is the first
// window chunk's word. TABLE_COARSE is a chunk table word's flag (`bake::TABLE_COARSE`): the
// block is the live queue's coarse pass. TABLE_FADING is another (`bake::TABLE_FADING`): the
// block's landing fade runs, and only then does a tap read the block's fade words. TABLE_FIRST
// is the word's other bits, the block's first word.

// One of the 2 x 2 cells (world cells of 1 << `shift` voxels) around voxel `v`'s centre in the
// plane of face `face` (its own cell's layer along the normal), and its bilinear weight by the
// centre's place between the cells' centres; `i` in 0..4. Cells are addressed in world cells, so
// the blend crosses a brick's border as it crosses a cell's.
struct StoreTap {
    cell: vec3<i32>,
    w: f32,
};

fn store_tap(v: vec3<i32>, face: u32, shift: u32, i: i32) -> StoreTap {
    let size = f32(1u << shift);
    let axis = face / 2u;
    let ta = (axis + 1u) % 3u;
    let tb = (axis + 2u) % 3u;
    let own = v >> vec3<u32>(shift);
    let g = (vec3<f32>(v) + 0.5) / size - 0.5;
    let lo = vec3<i32>(floor(g));
    let f = g - floor(g);
    // The two in-plane axes as masks: a store through a runtime vector index is not portable
    // (`shader_portability`), so the cell's coordinate is chosen per component.
    let axes = vec3<u32>(0u, 1u, 2u);
    let ma = axes == vec3<u32>(ta);
    let mb = axes == vec3<u32>(tb);
    let oa = i & 1;
    let ob = i >> 1u;
    let cell = select(select(own, lo + vec3<i32>(oa), ma), lo + vec3<i32>(ob), mb);
    let wa = select(1.0 - f[ta], f[ta], oa == 1);
    let wb = select(1.0 - f[tb], f[tb], ob == 1);
    return StoreTap(cell, wa * wb);
}

// The weight of a block's own words this frame in a fade stamped `at` (STORE_FADE_AT) of shape
// `shape`: `(d + 1) / frames` with `d` the frames since the stamp's frame; 1 outside the
// fade's frames (no stamp, the target from frame `frames - 1` on, and a frame behind the
// stamp, whose `d` wraps large). `bake::fade_weight` is the same test.
fn store_fade_weight(at: u32, shape: u32) -> f32 {
    let frames = shape & 31u;
    let d = params.frame - (at - 1u);
    if (at == 0u || frames == 0u || d >= frames - 1u) {
        return 1.0;
    }
    return f32(d + 1u) / f32(frames);
}

// The weight a fade stamped `at` of shape `shape` stood at in the frame before a block stamped
// `landed` landed on it, where that block's from value stays (the second link):
// `(landed - at) / frames`, 0 for one frame's two stamps; 1 where the fade had ended or there
// is none. `bake::link_weight` is the same test.
fn store_link_weight(at: u32, shape: u32, landed: u32) -> f32 {
    let frames = shape & 31u;
    let d = landed - at;
    if (at == 0u || d >= frames) {
        return 1.0;
    }
    return f32(d) / f32(frames);
}

// The octahedral coordinates in [-1, 1]^2 of unit `d`.
fn octa_fold(d: vec3<f32>) -> vec2<f32> {
    var p = d.xy / (abs(d.x) + abs(d.y) + abs(d.z));
    if (d.z < 0.0) {
        let s = select(vec2<f32>(-1.0), vec2<f32>(1.0), p >= vec2<f32>(0.0));
        p = (1.0 - abs(p.yx)) * s;
    }
    return p;
}

// The unit direction of octahedral coordinates `p` in [-1, 1]^2.
fn octa_unfold(p: vec2<f32>) -> vec3<f32> {
    var d = vec3<f32>(p, 1.0 - abs(p.x) - abs(p.y));
    if (d.z < 0.0) {
        let s = select(vec2<f32>(-1.0), vec2<f32>(1.0), d.xy >= vec2<f32>(0.0));
        d = vec3<f32>((1.0 - abs(d.yx)) * s, d.z);
    }
    return normalize(d);
}

// Octahedral encoding of unit `n` into two snorm16 values (as u16 bits). The six axis
// normals encode to -1, 0 and 1 exactly, so they decode exactly.
fn octa16_encode(n: vec3<f32>) -> vec2<u32> {
    let p = octa_fold(n);
    let q = vec2<i32>(round(clamp(p, vec2<f32>(-1.0), vec2<f32>(1.0)) * 32767.0));
    return bitcast<vec2<u32>>(q) & vec2<u32>(0xFFFFu);
}

fn octa16_decode(e: vec2<u32>) -> vec3<f32> {
    let q = bitcast<vec2<i32>>(e << vec2<u32>(16u)) >> vec2<u32>(16u);
    return octa_unfold(vec2<f32>(q) / 32767.0);
}

// How far off the hit the shadow ray starts, in voxels, along `shadow_normal`.
const SHADOW_OFFSET: f32 = 0.5;

// SHADOW_OFFSET's scale for the hit being shaded: 1, or an entity part's world voxels per model
// voxel, `coarse / detail` (`entity_shadow_scale`), so a shadow ray leaves a small or a large
// voxel by the same share of it.
var<private> shadow_scale: f32 = 1.0;

// One pixel's hit record, decoded from the hit buffer: `n` is the shading normal,
// `axis` the entry face's axis (-1: the ray started inside rock, or an entity's voxel, whose
// faces are not on the world's grid); `entity` an entity hit and `instance` its part's instance.
struct HitRecord {
    found: bool,
    translucent: bool,
    axis: i32,
    material: u32,
    p: vec3<f32>,
    t: f32,
    n: vec3<f32>,
    entity: bool,
    instance: u32,
    // The far field's level of a world hit (0 near, 1 to 3 a clip level).
    level: u32,
    // World hit reached through Snell refraction at a liquid surface (`HIT_REFRACTED`).
    refracted: bool,
    // World hit lying under a liquid span (`HIT_UNDER_LIQUID`).
    under_liquid: bool,
    // Cosmetic sub-voxel vegetation variant (`0` none, `1..=15` active, `ADR-0129`).
    subvoxel: u32,
};

// Entry face axis from hit flags (`-1` when started inside rock or on an entity hit, whose
// bits 3..4 hold the upper two bits of its 12-bit instance record instead, ADR-0127).
fn hit_axis(flags: u32) -> i32 {
    return select(i32((flags >> HIT_AXIS_SHIFT) & 3u) - 1, -1, (flags & HIT_ENTITY) != 0u);
}

// 12-bit entity instance record (`slot | gen_bit << 11`) unpacked from `info.w` when
// `HIT_ENTITY` is set: low 10 bits in bits 6..15, upper 2 bits in bits 3..4 (`HIT_AXIS_SHIFT`).
fn hit_entity_instance(flags: u32) -> u32 {
    return ((flags >> HIT_INSTANCE_SHIFT) & 1023u) | (((flags >> HIT_AXIS_SHIFT) & 3u) << 10u);
}

fn unpack_hit(pos: vec4<f32>, info: vec4<u32>) -> HitRecord {
    let flags = info.w;
    let is_ent = (flags & HIT_ENTITY) != 0u;
    let level = select((flags >> HIT_LEVEL_SHIFT) & 7u, 0u, is_ent);
    return HitRecord(
        (flags & HIT_FOUND) != 0u,
        (flags & HIT_TRANSLUCENT) != 0u,
        hit_axis(flags),
        info.z,
        pos.xyz,
        pos.w,
        octa16_decode(info.xy),
        is_ent,
        select(0u, hit_entity_instance(flags), is_ent),
        level,
        !is_ent && (flags & HIT_REFRACTED) != 0u,
        !is_ent && (flags & HIT_UNDER_LIQUID) != 0u,
        select((flags >> HIT_SUBVOXEL_SHIFT) & HIT_SUBVOXEL_MASK, 0u, is_ent),
    );
}

// Per-pixel liquid surface record packed into `vec4<u32>` (`16 B/px`, ADR-0029):
//   x = bitcast<u32>(t_s)          distance along the primary ray to the liquid surface (voxels)
//   y = bitcast<u32>(span_vox)     path length through liquid voxels along the refracted ray
//   z = octa16_encode(n_s)         surface shading normal (two snorm16 packed in lo/hi halves)
//   w = material | flags           material id in bits 0..16, LIQ_* flags in bits 16..32
struct LiquidRec {
    present: bool,
    submerged: bool,
    tir: bool,
    far_water: bool,
    floor_found: bool,
    t_s: f32,
    span_vox: f32,
    n: vec3<f32>,
    material: u32,
};

fn pack_liquid_rec(t_s: f32, span_vox: f32, n: vec3<f32>, material: u32, flags: u32) -> vec4<u32> {
    let enc = octa16_encode(n);
    return vec4<u32>(
        bitcast<u32>(t_s),
        bitcast<u32>(span_vox),
        (enc.x & 0xFFFFu) | ((enc.y & 0xFFFFu) << 16u),
        (material & 0xFFFFu) | (flags & 0xFFFF0000u),
    );
}

fn unpack_liquid_rec(raw: vec4<u32>) -> LiquidRec {
    let flags = raw.w & 0xFFFF0000u;
    let present = (flags & LIQ_PRESENT) != 0u;
    let n = select(
        vec3<f32>(0.0, 0.0, 1.0),
        octa16_decode(vec2<u32>(raw.z & 0xFFFFu, raw.z >> 16u)),
        present,
    );
    return LiquidRec(
        present,
        (flags & LIQ_SUBMERGED) != 0u,
        (flags & LIQ_TIR) != 0u,
        (flags & LIQ_FAR_WATER) != 0u,
        (flags & LIQ_FLOOR_FOUND) != 0u,
        bitcast<f32>(raw.x),
        bitcast<f32>(raw.y),
        n,
        raw.w & 0xFFFFu,
    );
}

// The shadow normal of a hit seen along `d`: an entity hit's turned face normal; else the
// entry face's normal, `-d` for a ray that started inside rock.
fn shadow_normal_of(rec: HitRecord, d: vec3<f32>) -> vec3<f32> {
    if (rec.entity) {
        return rec.n;
    }
    if (rec.subvoxel != 0u && rec.subvoxel < 12u) {
        return vec3<f32>(0.0, 0.0, 1.0);
    }
    if (rec.axis < 0) {
        return -d;
    }
    return select(vec3<f32>(0.0), vec3<f32>(-sign(d[rec.axis])), axis_mask(rec.axis));
}

// Where the shadow rays of a hit at `p` with shadow normal `ns` start: SHADOW_OFFSET (times
// `shadow_scale`) along `ns`. The shadow rays walk the voxels (`march`).
fn shadow_origin(p: vec3<f32>, ns: vec3<f32>) -> vec3<f32> {
    return p + ns * (SHADOW_OFFSET * shadow_scale);
}

// `p` projected through previous view `v` to a fractional pixel of the target (pixel
// centres at integer + 0.5, the view's jitter ignored); a negative x when it lies behind the
// view.
fn project_prev(v: View, p: vec3<f32>) -> vec2<f32> {
    let dir = p - v.origin;
    let z = dot(dir, v.fwd);
    if (z <= 1e-4) {
        return vec2<f32>(-1.0);
    }
    let x = dot(dir, v.right) / z;
    let y = dot(dir, v.up) / z;
    let u = (x + v.tan_left) / (v.tan_left + v.tan_right);
    let w = (v.tan_up - y) / (v.tan_up + v.tan_down);
    return vec2<f32>(v.rect.xy) + vec2<f32>(u, w) * vec2<f32>(v.rect.zw);
}

// The pixel of the previous frame a hit `p` of this frame's pixel reprojects to, as if both
// frames' rays went through their pixels' centres: `p` projected through previous view `v`,
// less this frame's jitter `j` (the offset of this pixel's ray from its centre). On a still
// camera every pixel maps onto its own centre whatever the two jitters, so history is never
// resampled across the moving sample lattice; with the jitter off it is `project_prev`. A
// negative x when `p` lies behind the view.
fn reproject_centered(v: View, j: vec2<f32>, p: vec3<f32>) -> vec2<f32> {
    let q = project_prev(v, p);
    if (q.x < 0.0) {
        return q;
    }
    return q - j;
}

// The key of face `face` of voxel `v`, two words: each coordinate's low 20 bits (the key wraps
// every 2^20 voxels, past any light radius), x then y's low 12 bits in word 0; y's high 8 bits,
// z, the face in bits 28..31 and a valid bit 31 in word 1, so word 1 is never 0. The bake's
// random sequence of a face is keyed by it (bake.wgsl).
fn face_seed_key(v: vec3<i32>, face: u32) -> vec2<u32> {
    let c = bitcast<vec3<u32>>(v) & vec3<u32>(0xFFFFFu);
    return vec2<u32>(c.x | (c.y << 20u), (c.y >> 12u) | (c.z << 8u) | (face << 28u) | 0x80000000u);
}

// Whether a hit reads the store (ADR-0046): an opaque cube face entered from air, a translucent
// solid in front of it or not (the solid filters what the face sends, ADR-0047), near, or a far
// record nearer than level 1's start (`Params::far_seam`'s x: a cell the dissolve turned, lit as
// the near face beside it). The light pass draws no emissive sample for it, and the temporal
// pass reads its brick record.
fn reads_store(rec: HitRecord) -> bool {
    return rec.found && rec.axis >= 0
        && (rec.level == 0u || rec.t < params.far_seam.x);
}

// The far estimate's weight in a far record's light over the ramp past level 1's start
// (`Params::far_seam`: x the start `s`, z the ramp's length): `(t - s) / ramp` over `[s, s +
// ramp)`, the store's light taking the rest; 1 for any other hit (inside `s` a far record reads
// the store whole, `reads_store`) and with no ramp set.
fn light_ramp_far(rec: HitRecord) -> f32 {
    let s = params.far_seam.x;
    let ramp = params.far_seam.z;
    if (!rec.found || rec.axis < 0 || rec.level == 0u || s <= 0.0 || ramp <= 0.0
        || rec.t < s) {
        return 1.0;
    }
    return min((rec.t - s) / ramp, 1.0);
}

// Whether an entity hit's emissive part is the store's: the light pass draws no emissive sample
// for it, and the temporal pass reads the store at the world faces around it (temporal.wgsl).
fn entity_reads_store(rec: HitRecord) -> bool {
    return rec.found && rec.entity;
}

// The voxel behind hit point `p` with face normal `nf`.
fn store_voxel(p: vec3<f32>, nf: vec3<f32>) -> vec3<i32> {
    return vec3<i32>(floor(p - 0.5 * nf));
}

// The entry face of a hit on `axis` with face normal `nf`.
fn store_face(axis: i32, nf: vec3<f32>) -> u32 {
    return 2u * u32(axis) + select(0u, 1u, nf[axis] > 0.0);
}

// The normal the light's filters (atrous.wgsl's `edge_weight`) compare for hit `rec` seen from
// `origin`: a cube-face hit's face normal, its axis signed toward the side of the face's plane
// `origin` lies on (the eye's side: `shadow_normal_of`'s sign of the ray `p - origin`; ADR-0049).
// A hit with no face axis keeps its shading normal.
fn filter_normal(rec: HitRecord, origin: vec3<f32>) -> vec3<f32> {
    if (rec.axis < 0) {
        return rec.n;
    }
    if (rec.subvoxel != 0u && rec.subvoxel < 12u) {
        return vec3<f32>(0.0, 0.0, 1.0);
    }
    let s = select(1.0, -1.0, rec.p[rec.axis] > origin[rec.axis]);
    return select(vec3<f32>(0.0), vec3<f32>(s), axis_mask(rec.axis));
}

// The entity mirror (`entities.rs`, ADR-0050): declared here so passes that reproject moved
// entity hits (`temporal.wgsl`, `fsr2/input.wgsl`) or check motion (`shade.wgsl`) need not link
// `entity.wgsl`'s BVH walk. Passes that do not call the helpers below leave binding 15 unused.
@group(0) @binding(15) var<storage, read> entity_data: array<u32>;

// Whether this pipeline draws entities at all. The hit and light passes have a variant with it
// false, which the frame dispatches while no part is drawn: the entity walk, its header read
// and its per-hit lookups fold away, and the pass does the work it did before entities.
override ENTITIES: bool = true;

// An instance's word 25 is `slot | generation << 11` (`entities/instances.rs`,
// INSTANCE_SLOT_BITS); the hit record keeps its low ENTITY_RECORD_BITS (12): the 11-bit slot
// and the generation's low bit, which differs between two consecutive frames whenever the slot's
// occupant changed. A reader of the instance's words masks the slot out with ENTITY_SLOT_MASK.
const ENTITY_SLOT_MASK: u32 = 2047u;
const ENTITY_RECORD_BITS: u32 = 12u;

fn entity_f(w: u32) -> f32 {
    return bitcast<f32>(entity_data[w]);
}

// Row `r` (three rows from word `w`) of a 3 x 4 transform applied to point `p`.
fn entity_row(w: u32, p: vec3<f32>, one: f32) -> f32 {
    return entity_f(w) * p.x + entity_f(w + 1u) * p.y + entity_f(w + 2u) * p.z + entity_f(w + 3u) * one;
}

// The 3 x 4 transform at word `w` applied to `p`, as a point (`one` 1) or a direction (0).
fn entity_xform(w: u32, p: vec3<f32>, one: f32) -> vec3<f32> {
    return vec3<f32>(entity_row(w, p, one), entity_row(w + 4u, p, one), entity_row(w + 8u, p, one));
}

// Whether hit `rec` is an entity's voxel whose part moved since the frame before
// (ENTITY_MOVED in its instance's flags).
fn entity_moved(rec: HitRecord) -> bool {
    if (!ENTITIES || !rec.entity) {
        return false;
    }
    let base = ENTITY_INSTANCE_WORD + (rec.instance & ENTITY_SLOT_MASK) * ENTITY_INSTANCE_WORDS;
    return (entity_data[base + 26u] & ENTITY_MOVED) != 0u;
}

// Where hit `rec` was in the frame before, in world voxels: for the voxel of a moved part, its
// point in the part's space carried through the instance's part-to-world of the frame before;
// for any other hit the point itself (a still part's two transforms are equal, and the round
// trip through them would only add rounding).
fn prev_world(rec: HitRecord) -> vec3<f32> {
    if (!entity_moved(rec)) {
        return rec.p;
    }
    let base = ENTITY_INSTANCE_WORD + (rec.instance & ENTITY_SLOT_MASK) * ENTITY_INSTANCE_WORDS;
    return entity_xform(base + 12u, entity_xform(base, rec.p, 1.0), 1.0);
}

// Whether two hit records can share history: both world hits, or both the voxels of the same
// instance slot under the same generation bit (a slot whose occupant changed between the two
// frames differs in that bit).
fn same_thing(a: HitRecord, b: HitRecord) -> bool {
    return a.entity == b.entity && a.instance == b.instance;
}
