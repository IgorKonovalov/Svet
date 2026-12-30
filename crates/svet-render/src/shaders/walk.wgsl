// The voxel walk over the brick-map mirror: the stateful DDA (`Walk`), `descend`, `lookup`,
// `march`, the translucent walk's cells, and the hit's shading normals (`mirror.wgsl` holds the
// stateless column, LOD, and `gradient27_normal` queries).
//
// A pixel takes the first view whose rectangle holds it (the first when none does). Its ray
// runs from the view's origin along `fwd + right x - up y`, x and y moving linearly across the
// rectangle from minus the left tangent to the right one and from the up tangent to minus the
// down one.
//
// Every ray walks the voxels: a solid voxel hits as its cube.
//
// World units are voxels. The walk is a DDA over cells of seven sizes: a chunk that is absent
// or empty (its table entry's EMPTY_BIT) is skipped as one 64^3 cell, a 2 x 2 x 2 group of
// bricks whose brick bits are all clear as one 16^3 cell, a uniform-air brick as one 8^3
// cell, and, when the masks flag is set, an empty 4^3 or 2^3 block or an empty voxel of a
// full brick as one cell of its size, each read from the brick's opaque line (its slot's unit
// 0), so the rest of the slot is read only for a voxel whose bit is set. With the masks flag
// clear every voxel of a full brick is one cell whose opaque bit is read as a pool word; with
// the skips flag clear every cell is one voxel (one mip
// cell in a LOD-only chunk), the comparison walk. A uniform solid brick is hit where the ray
// enters it. A LOD-only chunk is walked the same way at its mip level L, every size scaled by
// 2^L: a clear group of mip-bricks is one (16 * 2^L)^3 cell below level 3, a uniform-air
// mip-brick one (8 * 2^L)^3 cell, an empty block of a mip-brick one (4 * 2^L)^3 or
// (2 * 2^L)^3 cell, and each mip cell one (2^L)^3 cell. Every skip is aligned to its size, so
// a solid cell is always entered on its face. Each step leaves the current cell through its
// nearest face, the lower axis on a tie; the coordinate on the exit axis is set exactly from
// the face, and each other coordinate follows plane order (see `advance`): the voxel entered
// is a function of the plane crossings alone, never of the size of the cell left, so the
// walk finds the same voxel through the same face with every skip on or off. Across steps
// the walk holds its chunk, bits words, brick entry and mask words (see `Walk`), so the
// table is read on entering a chunk, the record entry on entering a brick, and the bits and
// mask words when the ray leaves the row or slab they cover.
//
// Translucent voxels are air to that walk. When it has read an entry flagged translucent and
// `translucent_layers` is not 0, a second walk runs from the ray origin to the opaque hit
// (`translucent_march`): it skips the same empty cells, an unflagged brick as a whole, and a
// flagged Full brick's clear 2^3 blocks from its two translucent words, and filters by the path
// length through the translucent voxels it enters (ADR-0047), up to `translucent_layers` voxels of
// them; what remains of the transmittance carries the opaque hit's colour.
//
// Cutaway (flag bit 10): the primary ray starts in a `passing` state that steps through solid
// cells (a uniform solid brick as one 8^3 cell, scaled by the mip cell; a solid voxel of a Full
// brick as one voxel) until it enters an empty cell of a resident chunk: an empty chunk, a
// clear group of bricks, a uniform-air or uniform-translucent brick, a clear block or an empty
// voxel of a Full brick. A chunk outside the window or absent from the table is not air, so a
// ray that crosses rock from absent space to absent space misses. Once cleared, the walk is
// the plain walk; a ray that starts in air clears it on its first cell. Shadow rays never pass.
// With the flag set a hit is shaded by a fixed hemisphere light, `albedo (0.3 + 0.7 (0.5 + 0.5
// n.z))` with world z up, with no lamp and no shadow ray, and a miss is the flat `CUTAWAY_SKY`.

const MAX_STEPS: u32 = 4096u;

// Set around a sky ray's walk (`sky_ray_open`, ADR-0070's amendment of 2026-11-18): `march`
// stops on entering an absent chunk (one the table holds no record for) as on leaving the
// window, and a miss records where the ray ended in `march_end`: at its length cap, on that
// chunk's face, or on the window's face. Clear, an absent chunk is air and `march_end` is not
// written.
var<private> sky_rule: bool = false;
var<private> march_end: vec3<f32>;

// What the walk found at a voxel: `size` is the edge of the empty cell to skip, or 0 for a
// solid voxel. A solid voxel of a uniform brick carries its `material` and `full` ABSENT; a
// solid voxel of a Full brick (or mip-brick) carries the brick's record entry in `full` and
// its index in the brick, and its material is read from the pool only by `cell_material`, so
// a walk that discards the material never reads it. `through` is the edge of the aligned
// solid cell a cutaway ray in its passing state steps through (0 for an empty cell), and
// `air` is set for an empty cell of a resident chunk, the cell that ends passing.
struct Cell {
    size: i32,
    material: u32,
    full: u32,
    index: u32,
    through: i32,
    air: bool,
};

// The walk's state across the steps of one `march`: the chunk it is in with its table entry
// decoded, the two brick bits words it last read, the brick it is in with its record entry,
// and the four opaque mask words it last read. Each is re-read only when its key changes, so
// per ray segment a level costs one read; what is held changes which loads are issued, never
// what `lookup` answers. Entering a chunk drops the bits words and the brick; the mask words
// are keyed by their global word index and stay until another slab is tested.
struct Walk {
    chunk: vec3<i32>,
    in_chunk: bool,
    // The table entry of `chunk`, and its decoded mip level, first entry and record base.
    entry: u32,
    level: u32,
    first: u32,
    base: u32,
    // `bits.x` is record word `bits_word` and `bits.y` the word two on; ABSENT holds nothing.
    bits_word: u32,
    bits: vec2<u32>,
    brick: vec3<i32>,
    in_brick: bool,
    brick_entry: u32,
    // Resolved `(shard, base_word)` of the current Full brick's slot (Plan 0149 Phase 3).
    brick_shard: u32,
    brick_base: u32,
    // `mask` holds mask words `mask_word`, + 2, + 4 and + 6 (keyed by the pool word index,
    // the slot's first unit times 16 plus the word): the four words of one 4^3 block row of a
    // brick (its x-slab of four layers and one y-half); ABSENT holds nothing.
    mask_word: u32,
    mask: vec4<u32>,
    // Set when a brick entry read since the reset carries TRANSLUCENT_BIT.
    saw_translucent: bool,
    // Set when a brick entry read since the reset carries TRANSLUCENT_BIT without
    // LIQUID_ONLY_BIT (i.e. holds at least one non-liquid translucent stained-glass voxel).
    saw_glass: bool,
    // With `shadow_styles`: `brick` holds a material whose style word has SHADOW_AS_BRICK.
    brick_styled: bool,
    // With `shadow_styles` and `absorb_on`: `brick` holds a material whose style word has
    // SHADOW_ABSORB.
    brick_absorb: bool,
    // Earliest ray `t` at which the primary march entered an unmirrored (`ABSENT`) near chunk,
    // or BIG when every traversed chunk was mirrored (Plan 0161 Phase 2).
    first_absent_t: f32,
};

var<private> walk: Walk;

// Set by `shadowed_styled` around its walk while some material's style word is set
// (LIGHTING_SHADOW_STYLES): a brick holding a material with SHADOW_AS_BRICK is solid from where
// the ray enters it, except the brick `styled_from` (the ray's origin's, world bricks of 8
// voxels), which the ray leaves rather than enters. Clear for every other walk.
var<private> shadow_styles: bool = false;

var<private> styled_from: vec3<i32>;

// Set around a lifted key ray (sky_light.wgsl's `ray_lift`) or sky ray (light.wgsl's `sky_ray`):
// `march` steps out of the voxel its origin lies in when that voxel is solid, rather than
// hitting it, so a one-voxel stair casts no shadow on its own tread.
var<private> skip_origin_cell: bool = false;

// Whether the absorbing step in `march` is active: false in the default light pipelines, true in
// the arms variants, the steps view and the bake (folded at pipeline creation, Plan 0152 Phase 4).
override WALK_ARMS: bool = false;

// Set around a key or sky ray while some material's style word is set (sky_light.wgsl's
// `sun_visibility_3d` and light.wgsl's `sky_ray`): in a brick holding a material with
// SHADOW_ABSORB, `march` steps through a solid voxel of such a material rather than hitting it,
// adding its sigma times the ray's length through the voxel's cell to `absorb_tau`; the ray's
// transmittance is `exp(-absorb_tau)`. Past ABSORB_TAU_MAX the ray counts as blocked. The coarse
// walk is off inside such a brick (its solid 2^3 blocks carry no material). Clear for every
// other walk.
var<private> absorb_on: bool = false;

var<private> absorb_tau: f32;

// The optical depth at which an absorbing ray stops as blocked: a transmittance of 3.4e-4.
const ABSORB_TAU_MAX: f32 = 8.0;

// The material style word's bit (`frame::SHADOW_AS_BRICK`): a shadow ray stops at a brick
// holding the material.
const STYLE_SHADOW_AS_BRICK: u32 = 1u;

// The material style word's bit (`frame::SHADOW_ABSORB`): a key or sky ray passes the
// material's voxels, attenuated by its sigma (bits STYLE_SIGMA_SHIFT on, thousandths a voxel).
const STYLE_ABSORB: u32 = 2u;
// The material style word's bit (`frame::SMOOTH_NORMAL`, Plan 0159 Phase 2): primary hits on this
// material take `gradient27_normal` at every distance even in face mode.
const STYLE_SMOOTH_NORMAL: u32 = 4u;
const STYLE_SIGMA_SHIFT: u32 = 8u;

// Material `m`'s style word: the third block of the emission-scale buffer, an integer as f32.
fn material_style(m: u32) -> u32 {
    return u32(emission_scale[2u * EMISSION_ROWS + m]);
}

// Whether the brick with record entry `entry` (not 0) holds a material whose style has bit
// `bit`: a uniform brick's material, or any id of a planar Full brick's palette (its
// 2^planes entries in the header); a Wide brick (no palette) never.
fn brick_styled(entry: u32, bit: u32) -> bool {
    if ((entry & FULL_BIT) == 0u) {
        return (material_style(entry & MATERIAL_MASK) & bit) != 0u;
    }
    let cls = (entry >> CLASS_SHIFT) & 7u;
    if (cls == CLASS_WIDE) {
        return false;
    }
    let n = 1u << class_planes(cls);
    for (var j = 0u; j < (n + 1u) / 2u; j++) {
        let pair = brick_pool_word(walk.brick_shard, walk.brick_base + HEADER_WORD + j);
        let a = pair & 0xFFFFu;
        let b = pair >> 16u;
        if ((a != 0u && (material_style(a) & bit) != 0u)
            || (2u * j + 1u < n && b != 0u && (material_style(b) & bit) != 0u)) {
            return true;
        }
    }
    return false;
}

// The stretch of the ray parameter over which `march` takes the coarse shadow walk's cells
// (`lookup_walk`); empty (BIG, -BIG) for the full walk. The light pass sets it around a
// shadow ray, leaving the first and last COARSE_MARGIN voxels to the full walk so the
// blocks the ray starts and ends in do not shadow it.
var<private> coarse_span: vec2<f32> = vec2<f32>(3.0e38, -3.0e38);

// Distance along a shadow ray beyond which a non-translucent, non-absorbing Full brick is
// treated as solid at 8^3 brick granularity without reading its pool mask (Plan 0156).
var<private> brick_coarse_t: f32 = 3.0e38;

// Whether `march` resolves its hit's material. The shadow rays (`shadowed`), which read only
// `found`, clear it around their `march` and restore it.
var<private> march_material: bool = true;

// True only in the steps view's pipelines: the walk counts its steps and loads (below).
// Every other pipeline compiles the counters out.
override COUNT_STEPS: bool = false;

// The walk's cost counters since the last reset: loop iterations of `march`, 32-bit storage
// loads from the mirror (table, record bits and entries, mask lines, the header's translucent
// words, the rest of the slots), and the pool loads among them: every slot word but a mask
// line's or a translucent word's. `main` resets them before the primary ray and reads them after it in the
// steps view. The loads count in the low half of `loads` and the pool loads in its high half
// (one register; a ray past 65535 loads would carry into the high half, far above the 255 the
// views clamp at).
var<private> walk_steps: u32;

var<private> loads: u32;

fn counted_loads() -> u32 {
    return loads & 0xFFFFu;
}

fn counted_pool_reads() -> u32 {
    return loads >> 16u;
}

fn reset_walk() {
    walk.in_chunk = false;
    walk.in_brick = false;
    walk.bits_word = ABSENT;
    walk.mask_word = ABSENT;
    walk.saw_translucent = false;
    walk.saw_glass = false;
    walk.first_absent_t = BIG;
}

// Read word `index` of pool shard `shard`, counted as a pool load.
fn brick_pool_word(shard: u32, index: u32) -> u32 {
    if (COUNT_STEPS) {
        loads += 0x10001u;
    }
    return shard_word(shard, index);
}

// Read word `index` of pool shard `shard` (mask line or translucent word), counted as a load only.
fn brick_mask_word(shard: u32, index: u32) -> u32 {
    if (COUNT_STEPS) {
        loads += 1u;
    }
    return shard_word(shard, index);
}

// Read four mask-line words (`base`, `+2`, `+4`, `+6`) from `shard` with one shard switch.
fn brick_mask4(shard: u32, base: u32) -> vec4<u32> {
    if (COUNT_STEPS) {
        loads += 4u;
    }
    switch shard {
        case 0u: {
            return vec4<u32>(
                brick_pool0[base],
                brick_pool0[base + 2u],
                brick_pool0[base + 4u],
                brick_pool0[base + 6u],
            );
        }
        case 1u: {
            return vec4<u32>(
                brick_pool1[base],
                brick_pool1[base + 2u],
                brick_pool1[base + 4u],
                brick_pool1[base + 6u],
            );
        }
        case 2u: {
            return vec4<u32>(
                brick_pool2[base],
                brick_pool2[base + 2u],
                brick_pool2[base + 4u],
                brick_pool2[base + 6u],
            );
        }
        default: {
            return vec4<u32>(
                brick_pool3[base],
                brick_pool3[base + 2u],
                brick_pool3[base + 4u],
                brick_pool3[base + 6u],
            );
        }
    }
}

fn record_word(w: u32) -> u32 {
    if (COUNT_STEPS) {
        loads += 1u;
    }
    return chunk_records[w];
}

// Whether the 2 x 2 x 2 group of bricks holding brick `b` of the walk's chunk has a brick that
// is not uniform air, from the record's brick bits. At level 0 brick (x, y, z) is bit
// x + 8 (y % 4) of word 2 z + y / 4, so a group's bits are two bytes in each of two words; at
// level 1 (entries x + 4 y + 16 z) one word holds the group; at level 2 the group is the whole
// level, entries 64..72; level 3 has no group. The words are read only when the group's first
// word is not the one held, so the groups of a row along x share one read.
fn group_occupied(b: vec3<i32>) -> bool {
    let g = vec3<u32>(b / 2);
    let base = walk.base;
    switch walk.level {
        case 0u: {
            let w = base + 4u * g.z + g.y / 2u;
            if (w != walk.bits_word) {
                walk.bits_word = w;
                walk.bits = vec2<u32>(record_word(w), record_word(w + 2u));
            }
            let m = 0x0303u << (2u * g.x + 16u * (g.y & 1u));
            return ((walk.bits.x | walk.bits.y) & m) != 0u;
        }
        case 1u: {
            let w = base + g.z;
            if (w != walk.bits_word) {
                walk.bits_word = w;
                walk.bits = vec2<u32>(record_word(w), 0u);
            }
            return (walk.bits.x & (0x00330033u << (2u * g.x + 8u * g.y))) != 0u;
        }
        case 2u: {
            let w = base + 2u;
            if (w != walk.bits_word) {
                walk.bits_word = w;
                walk.bits = vec2<u32>(record_word(w), 0u);
            }
            return (walk.bits.x & 0xFFu) != 0u;
        }
        default: {
            return true;
        }
    }
}

// The edge of the empty cell holding voxel `l` (index `i`) of the brick whose slot starts at
// `unit` (its opaque mask is the unit's 16 words): 4 or 2 for an empty block, 1 for an empty
// voxel, 0 for a set voxel.
// Layer z is words 2 z (rows 0..4) and 2 z + 1 (rows 4..8), bit x + 8 (y % 4); a 4^3 block
// (bx, by, bz) is the byte-wide nibbles 0x0F0F0F0F << 4 bx of words 2 (4 bz + k) + by, and a
// 2^3 block (cx, cy, cz) the bits 0x0303 << (2 cx + 16 (cy % 2)) of words
// 2 (2 cz + k) + cy / 2. The four 4^3 words are held across steps, and the 2^3 block's two
// words and the voxel's word are among them (layers 2 cz, 2 cz + 1 and z lie in the block's
// four layers, with the same y-half), so a step inside the slab issues no mask load.
fn mask_skip(unit: u32, l: vec3<u32>, i: u32) -> i32 {
    let q = l / 4u;
    let w = 8u * q.z + q.y;
    let w4 = unit * UNIT_WORDS + w;
    if (w4 != walk.mask_word) {
        walk.mask_word = w4;
        walk.mask = brick_mask4(walk.brick_shard, walk.brick_base + w);
    }
    let mk = walk.mask;
    if (((mk.x | mk.y | mk.z | mk.w) & (0x0F0F0F0Fu << (4u * q.x))) == 0u) {
        return 4;
    }
    let h = l / 2u;
    let j = 2u * ((l.z / 2u) & 1u);
    if (((mk[j] | mk[j + 1u]) & (0x0303u << (2u * h.x + 16u * (h.y & 1u)))) == 0u) {
        return 2;
    }
    if ((mk[l.z & 3u] & (1u << (i % 32u))) == 0u) {
        return 1;
    }
    return 0;
}

// Where voxel `v` lies in the hierarchy. `size` > 0 is an empty cell of that edge: a chunk
// outside the window, an absent or empty chunk, a clear 2 x 2 x 2 group of bricks or a
// uniform-air brick, each scaled by the mip cell, or one cell with the skips flag clear.
// Otherwise `entry` is the brick's record entry, `l` and `i` the voxel's position and index
// in the brick, `cell` the mip cell's edge and `level` the mip level. The table is read on
// entering a chunk and the record entry on entering a brick; a chunk outside the window
// touches no state. An entry carrying TRANSLUCENT_BIT marks the walk. `resident` is clear for
// a chunk outside the window or absent from the table.
struct Descent {
    size: i32,
    entry: u32,
    cell: i32,
    level: u32,
    l: vec3<u32>,
    i: u32,
    resident: bool,
};

fn empty_descent(size: i32) -> Descent {
    return Descent(size, 0u, 1, 0u, vec3<u32>(0u), 0u, true);
}

fn absent_descent(size: i32) -> Descent {
    return Descent(size, 0u, 1, 0u, vec3<u32>(0u), 0u, false);
}

fn descend(v: vec3<i32>) -> Descent {
    let skips = (params.flags & FLAG_SKIPS) != 0u;
    let chunk = floor_div(v, 64);
    let rel = chunk - params.window_min;
    let w = params.window_size;
    if (any(rel < vec3<i32>(0)) || any(rel >= w)) {
        return absent_descent(64);
    }
    if (!walk.in_chunk || any(chunk != walk.chunk)) {
        walk.in_chunk = true;
        walk.chunk = chunk;
        walk.in_brick = false;
        walk.bits_word = ABSENT;
        // Wrapped addressing: the table is indexed by the chunk coordinate modulo the window
        // size, and the range check above keeps every lookup inside the current window.
        let wr = wrap_rel3(rel, window_min_mod(), w);
        if (COUNT_STEPS) {
            loads += 1u;
        }
        let t = chunk_table[u32(wr.x + w.x * (wr.y + w.y * wr.z))];
        walk.entry = t;
        // A full chunk is level 0: voxels in 8^3 bricks, 8 bricks to an edge. A LOD record
        // holds level L's cells in 8^3 mip-bricks, 8 >> L to an edge, from entry 0, 64 or 72.
        walk.level = 0u;
        walk.first = 0u;
        if (t != ABSENT && (t & LOD_BIT) != 0u) {
            walk.level = lod_level(chunk);
            walk.first = select(select(72u, 64u, walk.level == 2u), 0u, walk.level == 1u);
        }
        walk.base = (t & RECORD_MASK) * RECORD_WORDS;
    }
    let t = walk.entry;
    if (t == ABSENT) {
        return absent_descent(select(1, 64, skips));
    }
    if (skips && (t & EMPTY_BIT) != 0u) {
        return empty_descent(64);
    }
    let level = walk.level;
    let cell = 1 << level;
    let e = 8 >> level;
    let c = (v - chunk * 64) >> vec3<u32>(level);
    let b = c / 8;
    if (skips && !group_occupied(b)) {
        return empty_descent(16 * cell);
    }
    if (!walk.in_brick || any(b != walk.brick)) {
        walk.in_brick = true;
        walk.brick = b;
        walk.brick_entry =
            record_word(walk.base + ENTRY_WORD + walk.first + u32(b.x + e * (b.y + e * b.z)));
        if ((walk.brick_entry & FULL_BIT) != 0u) {
            let slot = shard_index(walk.brick_entry & UNIT_MASK, 0u, params.units_per_shard);
            walk.brick_shard = slot.x;
            walk.brick_base = slot.y;
        }
        let has_t = (walk.brick_entry & TRANSLUCENT_BIT) != 0u;
        walk.saw_translucent = walk.saw_translucent || has_t;
        walk.saw_glass = walk.saw_glass || (has_t && (walk.brick_entry & LIQUID_ONLY_BIT) == 0u);
        walk.brick_styled = shadow_styles && walk.brick_entry != 0u
            && brick_styled(walk.brick_entry, STYLE_SHADOW_AS_BRICK);
        walk.brick_absorb = shadow_styles && absorb_on && walk.brick_entry != 0u
            && brick_styled(walk.brick_entry, STYLE_ABSORB);
    }
    let entry = walk.brick_entry;
    if (entry == 0u) {
        return empty_descent(select(cell, 8 * cell, skips));
    }
    let l = c - b * 8;
    return Descent(0, entry, cell, level, vec3<u32>(l), u32(l.x + 8 * (l.y + 8 * l.z)), true);
}

// The material of voxel `i` of the Full brick with record entry `entry`, a voxel that is not
// air: a Wide brick's u16 id directly; a planar brick's palette entry, its index assembled
// from one bit of each plane, read from the header.
fn voxel_material(entry: u32, i: u32) -> u32 {
    let cls = (entry >> CLASS_SHIFT) & 7u;
    let shard = walk.brick_shard;
    let base = walk.brick_base;
    if (cls == CLASS_WIDE) {
        let word = brick_pool_word(shard, base + PAYLOAD_WORD + i / 2u);
        return (word >> ((i & 1u) * 16u)) & 0xFFFFu;
    }
    var index = 0u;
    let planes = class_planes(cls);
    for (var k = 0u; k < planes; k++) {
        let w = brick_pool_word(shard, base + PAYLOAD_WORD + UNIT_WORDS * k + i / 32u);
        index |= ((w >> (i % 32u)) & 1u) << k;
    }
    let pair = brick_pool_word(shard, base + HEADER_WORD + index / 2u);
    return (pair >> ((index & 1u) * 16u)) & 0xFFFFu;
}

// The material of solid cell `c`: a uniform brick's from its entry, a Full brick's voxel's
// read from the pool.
fn cell_material(c: Cell) -> u32 {
    if (c.full != ABSENT) {
        return voxel_material(c.full, c.index);
    }
    return c.material;
}

// The cell the opaque walk finds at voxel `v`, its material resolved. A translucent voxel is
// air to it: a uniform translucent brick is one empty 8^3 cell, and a translucent voxel of a
// Full brick has no bit in the opaque mask (with the mask tests off its opaque bit is read
// alone).
fn lookup(v: vec3<i32>) -> Cell {
    var c = lookup_walk(v, false, false);
    if (c.size == 0) {
        c.material = cell_material(c);
        c.full = ABSENT;
    }
    return c;
}

// Whether voxel `v` is solid to the opaque walk: `lookup(v).size == 0` without the material.
fn solid_at(v: vec3<i32>) -> bool {
    return lookup_walk(v, false, false).size == 0;
}

// The first non-air material id in a brick (used by coarse reflection hits when
// `march_material` is true and `brick_coarse` triggers so distant reflection bounces avoid
// per-voxel bit-plane decodes, ADR-0029).
fn brick_first_material(entry: u32) -> u32 {
    if ((entry & FULL_BIT) == 0u) {
        return entry & MATERIAL_MASK;
    }
    let cls = (entry >> CLASS_SHIFT) & 7u;
    if (cls == CLASS_WIDE) {
        return brick_pool_word(walk.brick_shard, walk.brick_base + PAYLOAD_WORD) & 0xFFFFu;
    }
    let pair = brick_pool_word(walk.brick_shard, walk.brick_base + HEADER_WORD);
    let a = pair & 0xFFFFu;
    let b = pair >> 16u;
    return select(b, a, a != 0u);
}

// The opaque walk's cell at `v`, a Full brick's solid voxel's material unread (see `Cell`),
// or with `coarse` the coarse shadow walk's cell: a Full brick's voxel in a 2^3 block with a
// set opaque bit is solid without a pool read (the block's other voxels too), so the walk
// reads chunk bits, brick bits and one mask line per brick and never a voxel. With
// `brick_coarse`, any non-translucent non-absorbing Full brick stops at 8^3 brick scale with
// no pool read (Plan 0156). Without the masks flag the coarse walk is the full one.
fn lookup_walk(v: vec3<i32>, coarse: bool, brick_coarse: bool) -> Cell {
    let dsc = descend(v);
    if (dsc.size != 0) {
        return Cell(dsc.size, 0u, ABSENT, 0u, 0, dsc.resident);
    }
    let skips = (params.flags & FLAG_SKIPS) != 0u;
    let entry = dsc.entry;
    let cell = dsc.cell;
    if (shadow_styles && walk.brick_styled && any((v >> vec3<u32>(3u)) != styled_from)) {
        return Cell(0, 0u, ABSENT, 0u, cell, false);
    }
    if ((entry & FULL_BIT) == 0u) {
        let brick = select(cell, 8 * cell, skips);
        if ((entry & TRANSLUCENT_BIT) != 0u) {
            return Cell(brick, 0u, ABSENT, 0u, 0, true);
        }
        return Cell(0, entry & MATERIAL_MASK, ABSENT, 0u, brick, false);
    }
    if (brick_coarse && (entry & TRANSLUCENT_BIT) == 0u && !walk.brick_absorb) {
        var mat = 0u;
        if (march_material) {
            mat = brick_first_material(entry);
        }
        return Cell(0, mat, ABSENT, 0u, 8 * cell, false);
    }
    let unit = entry & UNIT_MASK;
    let masked = skips && (params.flags & FLAG_MASKS) != 0u;
    if (masked) {
        let size = mask_skip(unit, dsc.l, dsc.i);
        if (coarse && size < 2 && !walk.brick_absorb) {
            return Cell(0, 0u, ABSENT, 0u, cell, false);
        }
        if (size != 0) {
            return Cell(size * cell, 0u, ABSENT, 0u, 0, true);
        }
    } else if (((brick_pool_word(walk.brick_shard, walk.brick_base + dsc.i / 32u) >> (dsc.i % 32u)) & 1u) == 0u) {
        // Without the mask tests the voxel's opaque bit is read alone: clear is air or a
        // translucent voxel, both air to this walk.
        return Cell(cell, 0u, ABSENT, 0u, 0, true);
    }
    return Cell(0, 0u, entry, dsc.i, cell, false);
}

// What the translucent walk finds at voxel `v`: `size` > 0 is a cell holding no translucent
// voxel (the hierarchy's empty cells; an unflagged brick, uniform or Full, as 8^3; a flagged
// Full brick's clear 2^3 block from its translucent words; an air or opaque voxel as one
// cell), else `material` is the translucent voxel's. `cell` is the mip cell's edge.
struct TCell {
    size: i32,
    material: u32,
    cell: i32,
};

fn tlookup(v: vec3<i32>) -> TCell {
    let dsc = descend(v);
    if (dsc.size != 0) {
        return TCell(dsc.size, 0u, dsc.cell);
    }
    let skips = (params.flags & FLAG_SKIPS) != 0u;
    let entry = dsc.entry;
    let cell = dsc.cell;
    if ((entry & TRANSLUCENT_BIT) == 0u) {
        return TCell(select(cell, 8 * cell, skips), 0u, cell);
    }
    if ((entry & FULL_BIT) == 0u) {
        return TCell(0, entry & MATERIAL_MASK, cell);
    }
    if (skips) {
        let l = dsc.l;
        let block = l.x / 2u + 4u * (l.y / 2u) + 16u * (l.z / 2u);
        let tw = brick_mask_word(
            walk.brick_shard,
            walk.brick_base + HEADER_WORD + HEADER_TRANSLUCENT_WORD + block / 32u,
        );
        if ((tw & (1u << (block % 32u))) == 0u) {
            return TCell(2 * cell, 0u, cell);
        }
    }
    let i = dsc.i;
    if (((entry >> CLASS_SHIFT) & 7u) == CLASS_WIDE) {
        // A Wide brick's id says it all: 0 is air.
        let m = voxel_material(entry, i);
        if (m == 0u || !is_translucent(m)) {
            return TCell(cell, 0u, cell);
        }
        return TCell(0, m, cell);
    }
    // A planar brick's translucent unit follows its planes: a clear bit is air or opaque.
    let t = brick_pool_word(
        walk.brick_shard,
        walk.brick_base + PAYLOAD_WORD + UNIT_WORDS * payload_units(entry) + i / 32u,
    );
    if (((t >> (i % 32u)) & 1u) == 0u) {
        return TCell(cell, 0u, cell);
    }
    return TCell(0, voxel_material(entry, i), cell);
}

// Bounded translucent transmittance along `o + d t` for `0 <= t < t_end` (ADR-0121, ADR-0131):
// walks `tlookup` up to `params.translucent_layers` decimetres (`glass_path_cap()` voxels) of
// translucent path length, scaling each segment's exponent by `glass_dm_per_voxel()` and skipping
// non-`TRANSLUCENT_BIT` bricks in 8-voxel jumps. Returns RGB transmittance in `xyz` and the
// entry distance `t_glass` of the first translucent voxel in `w` (`-1.0` if none entered).
fn translucent_transmit_dist(o: vec3<f32>, d: vec3<f32>, t_end: f32) -> vec4<f32> {
    var transmit = vec3<f32>(1.0);
    var t_glass = -1.0;
    let cap = glass_path_cap();
    let dm_per_vox = glass_dm_per_voxel();
    if (cap <= 0.0 || t_end <= 0.0) {
        return vec4<f32>(transmit, t_glass);
    }
    let bmin_i = params.window_min * 64;
    let bmax_i = (params.window_min + params.window_size) * 64;
    let inv = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
    let entry = enter_window(o, d, inv);
    if (!entry.found) {
        return vec4<f32>(transmit, t_glass);
    }
    reset_walk();
    if (entry.t > 0.0) {
        walk.first_absent_t = 0.0;
    }
    var t = entry.t;
    var v = entry.v;
    var len = 0.0;
    let skips = (params.flags & FLAG_SKIPS) != 0u;
    for (var step = 0u; step < MAX_STEPS; step++) {
        if (COUNT_STEPS) {
            walk_steps += 1u;
        }
        if (any(v < bmin_i) || any(v >= bmax_i) || t >= t_end) {
            return vec4<f32>(transmit, t_glass);
        }
        let c = tlookup(v);
        let liq_only = c.size == 0 && (walk.brick_entry & LIQUID_ONLY_BIT) != 0u && skips;
        let size = select(c.size, select(c.cell, 8 * c.cell, liq_only), c.size == 0);
        let exit = exit_cell(o, d, inv, v, size);
        if (c.size == 0 && !is_liquid(c.material)) {
            if (t_glass < 0.0) {
                t_glass = t;
            }
            let seg = max(min(min(exit.t, t_end) - t, cap - len), 0.0);
            transmit *= pow(material_glass_tint(c.material), vec3<f32>(seg * dm_per_vox));
            len += seg;
            if (len >= cap) {
                return vec4<f32>(transmit, t_glass);
            }
        }
        t = exit.t;
        v = exit.v;
    }
    return vec4<f32>(transmit, t_glass);
}

// Total path length in voxels through `LIQUID` voxels along `o + d t` for `0 <= t < t_end`
// (ADR-0029): walks `tlookup` without `translucent_layers`'s cap, stepping uniform liquid
// bricks in one aligned 8^3 jump when `FLAG_SKIPS` is set.
fn liquid_span(o: vec3<f32>, d: vec3<f32>, t_end: f32) -> f32 {
    if (t_end <= 0.0) {
        return 0.0;
    }
    let bmin_i = params.window_min * 64;
    let bmax_i = (params.window_min + params.window_size) * 64;
    let inv = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
    let entry = enter_window(o, d, inv);
    if (!entry.found) {
        return 0.0;
    }
    reset_walk();
    var t = entry.t;
    var v = entry.v;
    var span = 0.0;
    let skips = (params.flags & FLAG_SKIPS) != 0u;
    for (var step = 0u; step < MAX_STEPS; step++) {
        if (any(v < bmin_i) || any(v >= bmax_i) || t >= t_end) {
            return span;
        }
        let c = tlookup(v);
        let uniform_brick = c.size == 0 && (walk.brick_entry & FULL_BIT) == 0u && skips;
        let size = select(c.size, select(c.cell, 8 * c.cell, uniform_brick), c.size == 0);
        let exit = exit_cell(o, d, inv, v, size);
        if (c.size == 0 && is_liquid(c.material)) {
            span += max(min(exit.t, t_end) - t, 0.0);
        }
        t = exit.t;
        v = exit.v;
    }
    return span;
}

// First exit from a `LIQUID` body into non-liquid air along `o + d t` for `0 <= t < t_end`
// when the ray starts submerged inside liquid (ADR-0029, Snell's window & TIR). Distinguishes
// exiting liquid into air (`found = true`, liquid-to-air interface) from hitting an underwater
// opaque solid voxel (`found = false`, `t` holds the liquid span up to the solid hit or window
// exit so submerged floor rays need no second `liquid_span` walk).
struct LiquidExit {
    found: bool,
    t: f32,
    axis: i32,
};

fn liquid_exit(o: vec3<f32>, d: vec3<f32>, t_end: f32) -> LiquidExit {
    var miss = LiquidExit(false, 0.0, -1);
    if (t_end <= 0.0) {
        return miss;
    }
    let bmin_i = params.window_min * 64;
    let bmax_i = (params.window_min + params.window_size) * 64;
    let inv = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
    let entry = enter_window(o, d, inv);
    if (!entry.found) {
        return miss;
    }
    reset_walk();
    var t = entry.t;
    var v = entry.v;
    var axis = entry.axis;
    let skips = (params.flags & FLAG_SKIPS) != 0u;
    for (var step = 0u; step < MAX_STEPS; step++) {
        if (any(v < bmin_i) || any(v >= bmax_i) || t >= t_end) {
            return LiquidExit(false, min(t, t_end), -1);
        }
        let c = tlookup(v);
        if (c.size != 0 || !is_liquid(c.material)) {
            if (axis >= 0 && !solid_at(v)) {
                return LiquidExit(true, t, axis);
            }
            return LiquidExit(false, t, -1);
        }
        let uniform_brick = (walk.brick_entry & FULL_BIT) == 0u && skips;
        let size = select(c.cell, 8 * c.cell, uniform_brick);
        let exit = exit_cell(o, d, inv, v, size);
        t = exit.t;
        axis = exit.axis;
        v = exit.v;
    }
    return LiquidExit(false, min(t, t_end), -1);
}

// Metric Beer-Lambert shadow-ray transmittance `exp(-sum(sigma_a * L_m))` through `LIQUID`
// voxels along `o + d t` for `0 <= t < t_end` (ADR-0029): used by per-frame shadow rays from
// `HIT_UNDER_LIQUID` hits while leaving `bake::Store` unchanged. Stops once an upward ray that
// already crossed liquid exits into an empty brick above the column top, avoiding 1,500-voxel
// air walks to the window boundary.
fn liquid_shadow_transmit(o: vec3<f32>, d: vec3<f32>, t_end: f32) -> vec3<f32> {
    if (t_end <= 0.0) {
        return vec3<f32>(1.0);
    }
    let bmin_i = params.window_min * 64;
    let bmax_i = (params.window_min + params.window_size) * 64;
    let inv = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
    let entry = enter_window(o, d, inv);
    if (!entry.found) {
        return vec3<f32>(1.0);
    }
    reset_walk();
    var t = entry.t;
    var v = entry.v;
    var tau = vec3<f32>(0.0);
    var seen_liquid = false;
    let skips = (params.flags & FLAG_SKIPS) != 0u;
    for (var step = 0u; step < MAX_STEPS; step++) {
        if (any(v < bmin_i) || any(v >= bmax_i) || t >= t_end) {
            return exp(-tau);
        }
        let c = tlookup(v);
        if (c.size == 0 && is_liquid(c.material)) {
            seen_liquid = true;
            let uniform_brick = (walk.brick_entry & FULL_BIT) == 0u && skips;
            let size = select(c.cell, 8 * c.cell, uniform_brick);
            let exit = exit_cell(o, d, inv, v, size);
            let seg_m = max(min(exit.t, t_end) - t, 0.0) * params.voxel_size;
            tau += liquid_absorption_m(c.material) * seg_m;
            if (all(tau > vec3<f32>(9.0))) {
                return vec3<f32>(0.0);
            }
            t = exit.t;
            v = exit.v;
        } else {
            if (seen_liquid && d.z > 0.0 && c.size >= 8 && above_column(o + d * t)) {
                return exp(-tau);
            }
            let size = select(c.size, c.cell, c.size == 0);
            let exit = exit_cell(o, d, inv, v, size);
            t = exit.t;
            v = exit.v;
        }
    }
    return exp(-tau);
}

// Callers invoke this only when an unoccluded opaque walk saw `walk.saw_translucent` and
// `params.translucent_layers > 0`.
fn translucent_transmit(o: vec3<f32>, d: vec3<f32>, t_end: f32) -> vec3<f32> {
    return translucent_transmit_dist(o, d, t_end).xyz;
}

// The voxel holding `p` on a ray of direction `d`: on an axis the ray travels down, a position
// exactly on a voxel boundary belongs to the voxel below.
fn voxel_at(p: vec3<f32>, d: vec3<f32>) -> vec3<i32> {
    return vec3<i32>(select(floor(p), ceil(p) - 1.0, d < vec3<f32>(0.0)));
}

// The voxel the ray `o + d t` is in after crossing the plane `face` of axis `k` at `t`, by
// plane order. On axis `k` the coordinate is the voxel on the far side of `face`. On each
// other axis `j` the ray has crossed every voxel plane `B` whose crossing
// `t_j(B) = (B - o_j) inv_j` sorts before `(t, k)` in `(t, axis)` lexicographic order, and no
// other: the order the exit test in `march` takes the planes in (nearest first, the lower
// axis on a tie), so the result does not depend on the size of the cell the ray has left,
// and a walk over any aligned empty cells enters the same voxels as the walk over single
// voxels. The off-axis coordinates are estimated from the float position, which rounds and
// may be contracted into an FMA, then moved by at most one plane each way: back one when the
// plane into the estimated voxel is not crossed, forward one when the plane out of it is.
// The planes are tested with the exit test's own expression, so the two agree bit for bit.
// An axis the ray does not move along keeps its estimate.
fn advance(o: vec3<f32>, d: vec3<f32>, inv: vec3<f32>, t: f32, k: i32, face: i32) -> vec3<i32> {
    var v = voxel_at(o + d * t, d);
    let up = d > vec3<f32>(0.0);
    let moving = d != vec3<f32>(0.0);
    let step = select(vec3<i32>(-1), vec3<i32>(1), up);
    // The plane the ray crosses into the estimated voxel, and the one it crosses out of it.
    let into = select(v + 1, v, up);
    let out = into + step;
    let t_into = (vec3<f32>(into) - o) * inv;
    let t_out = (vec3<f32>(out) - o) * inv;
    let lower = vec3<i32>(0, 1, 2) < vec3<i32>(k);
    let crossed_into = (t_into < vec3<f32>(t)) | ((t_into == vec3<f32>(t)) & lower);
    let crossed_out = (t_out < vec3<f32>(t)) | ((t_out == vec3<f32>(t)) & lower);
    v = select(v, v - step, moving & !crossed_into);
    v = select(v, v + step, moving & crossed_out);
    return select(v, vec3<i32>(select(face - 1, face, d[k] > 0.0)), axis_mask(k));
}

// Where the ray `o + d t` (`inv` the reciprocal of `d`, BIG where `d` is 0) enters the mirror
// window: `found` clear when it misses it, else the first `t >= 0` inside, the voxel there
// (clamped into the window), and the axis of the window face it entered through (-1 when the
// ray starts inside). Entering through a face, the voxel is set from the face's plane: the
// window's minimum plane on the way up, its maximum plane on the way down.
struct Entry {
    found: bool,
    t: f32,
    v: vec3<i32>,
    axis: i32,
};

fn enter_window(o: vec3<f32>, d: vec3<f32>, inv: vec3<f32>) -> Entry {
    let bmin_i = params.window_min * 64;
    let bmax_i = (params.window_min + params.window_size) * 64;
    let bmin = vec3<f32>(bmin_i);
    let bmax = vec3<f32>(bmax_i);
    let ta = (bmin - o) * inv;
    let tb = (bmax - o) * inv;
    let tmin = min(ta, tb);
    let tmax = max(ta, tb);
    let t0 = max(max(tmin.x, tmin.y), tmin.z);
    let t1 = min(min(tmax.x, tmax.y), tmax.z);
    if (t1 < max(t0, 0.0)) {
        return Entry(false, 0.0, vec3<i32>(0), -1);
    }
    let t = max(t0, 0.0);
    var axis = -1;
    var v = voxel_at(o + d * t, d);
    if (t0 > 0.0) {
        axis = select(select(2, 1, tmin.y == t0), 0, tmin.x == t0);
        let face = select(bmax_i[axis], bmin_i[axis], d[axis] > 0.0);
        v = advance(o, d, inv, t, axis, face);
    }
    return Entry(true, t, clamp(v, bmin_i, bmax_i - vec3<i32>(1)), axis);
}

// Where the ray leaves the aligned cell of edge `size` holding voxel `v`: through its nearest
// face, the lower axis on a tie (the same `(t, axis)` order `advance` crosses the other axes'
// planes in), at `t`, into voxel `v`, across `axis`.
struct Exit {
    t: f32,
    v: vec3<i32>,
    axis: i32,
};

fn exit_cell(o: vec3<f32>, d: vec3<f32>, inv: vec3<f32>, v: vec3<i32>, size: i32) -> Exit {
    // `size` is a power of two: clearing the low bits rounds toward minus infinity.
    let cell_min = v & vec3<i32>(-size);
    let edge = cell_min + select(vec3<i32>(0), vec3<i32>(size), d > vec3<f32>(0.0));
    let tk = select(vec3<f32>(BIG), (vec3<f32>(edge) - o) * inv, d != vec3<f32>(0.0));
    var k = 0;
    if (tk.y < tk[k]) { k = 1; }
    if (tk.z < tk[k]) { k = 2; }
    return Exit(tk[k], advance(o, d, inv, tk[k], k, edge[k]), k);
}


// The ray parameter where it leaves cube `v`.
fn cube_exit(o: vec3<f32>, d: vec3<f32>, inv: vec3<f32>, v: vec3<i32>) -> f32 {
    let edge = vec3<f32>(v) + select(vec3<f32>(0.0), vec3<f32>(1.0), d > vec3<f32>(0.0));
    let tk = select(vec3<f32>(BIG), (edge - o) * inv, d != vec3<f32>(0.0));
    return min(min(tk.x, tk.y), tk.z);
}

// The first solid voxel along `o + d t` for `0 <= t <= t_limit`, its material read once, at
// the hit, unless `march_material` is clear (then 0). With `cutaway` set the walk starts
// passing: solid cells are stepped through until the first empty cell of a resident chunk.
// Where the near walk ends along a primary ray: level 1's start under the far field
// (far_field.wgsl's `far_begin`), else BIG.
var<private> near_limit: f32 = BIG;

fn march(o: vec3<f32>, d: vec3<f32>, t_limit: f32, cutaway: bool) -> Hit {
    var miss = Hit(false, vec3<i32>(0), -1, 0.0, 0u);
    walk.saw_translucent = false;
    walk.saw_glass = false;
    let bmin_i = params.window_min * 64;
    let bmax_i = (params.window_min + params.window_size) * 64;
    let inv = select(vec3<f32>(BIG), 1.0 / d, d != vec3<f32>(0.0));
    let entry = enter_window(o, d, inv);
    if (!entry.found) {
        march_end = o;
        return miss;
    }

    reset_walk();
    if (entry.t > 0.0) {
        walk.first_absent_t = 0.0;
    }
    var t = entry.t;
    var axis = entry.axis;
    var v = entry.v;
    var passing = cutaway;

    for (var step = 0u; step < MAX_STEPS; step++) {
        if (COUNT_STEPS) {
            walk_steps += 1u;
        }
        if (any(v < bmin_i) || any(v >= bmax_i)) {
            march_end = o + d * t;
            return miss;
        }
        if (t > min(t_limit, near_limit)) {
            march_end = o + d * min(t_limit, near_limit);
            return miss;
        }
        let c = lookup_walk(v, t >= coarse_span.x && t <= coarse_span.y, t >= brick_coarse_t);
        if (c.size != 0 && !c.air) {
            // An absent chunk (an empty cell that is not a resident chunk's).
            if (sky_rule) {
                march_end = o + d * t;
                return miss;
            }
            walk.first_absent_t = min(walk.first_absent_t, t);
        }
        var size = c.size;
        if (passing) {
            if (size == 0) {
                size = c.through;
            } else if (c.air) {
                passing = false;
            }
        }
        if (WALK_ARMS) {
            if (size == 0 && absorb_on && walk.brick_absorb) {
                let style = material_style(cell_material(c));
                if ((style & STYLE_ABSORB) != 0u) {
                    size = max(c.through, 1);
                    let x = exit_cell(o, d, inv, v, size).t - t;
                    absorb_tau += 0.001 * f32(style >> STYLE_SIGMA_SHIFT) * x;
                    if (absorb_tau > ABSORB_TAU_MAX) {
                        return Hit(true, v, axis, t, 0u);
                    }
                }
            }
        }
        if (size == 0 && skip_origin_cell && step == 0u) {
            size = 1;
        }
        if (size == 0) {
            var m = 0u;
            if (march_material) {
                m = cell_material(c);
            }
            return Hit(true, v, axis, t, m);
        }
        let exit = exit_cell(o, d, inv, v, size);
        t = exit.t;
        v = exit.v;
        axis = exit.axis;
    }
    march_end = o + d * t;
    return miss;
}

// The normal of the face the ray entered the hit voxel through; `-d` when the ray started
// inside rock.
fn face_normal(d: vec3<f32>, h: Hit) -> vec3<f32> {
    var n = -d;
    if (h.axis >= 0) {
        n = select(vec3<f32>(0.0), vec3<f32>(-sign(d[h.axis])), axis_mask(h.axis));
    }
    return n;
}

// The shading normal of hit `h` of a ray of view `v` under the current normal mode. A ray that
// starts inside rock (no entry face) keeps the face-mode normal in every mode. Face mode blends
// toward the 27-count gradient by `far_normal_weight`; at weight 0 it reads no neighbour.
fn surface_normal(v: View, o: vec3<f32>, d: vec3<f32>, h: Hit) -> vec3<f32> {
    let nf = face_normal(d, h);
    if (h.axis < 0) {
        return nf;
    }
    let smooth_mat = (material_style(h.material) & STYLE_SMOOTH_NORMAL) != 0u;
    let grad_only = normal_mode() == NORMAL_GRADIENT27 || smooth_mat;
    let w = select(far_normal_weight(v, h.t), 1.0, grad_only);
    if (w <= 0.0) {
        return nf;
    }
    // The reading hook (LightHooks::far_window_up): the far normal's hits held at +z.
    if (!grad_only && (params.lighting2 & LIGHTING2_HOOK_FAR_WINDOW_UP) != 0u) {
        return vec3<f32>(0.0, 0.0, 1.0);
    }
    let g = gradient27_normal(h, nf);
    if (w >= 1.0) {
        return g;
    }
    let m = mix(nf, g, w);
    let l2 = dot(m, m);
    return select(nf, m * inverseSqrt(max(l2, 1e-12)), l2 > 1e-12);
}

// The direction the shadow ray of a voxel-walk hit `h` leaves along: its entry face's normal:
// the offset is a robustness step out of the surface, not part of the look.
fn shadow_normal(d: vec3<f32>, h: Hit) -> vec3<f32> {
    return face_normal(d, h);
}
