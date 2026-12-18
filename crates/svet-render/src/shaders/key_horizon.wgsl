// The key light's column horizon (ADR-0079, ADR-0084): the march over the column map,
// continued over the clip levels' column tiles (Plan 0033 Phase 6), which the sun term's pass
// (far_sun.wgsl) walks once a map cell (ADR-0112), and the term's read at a hit. Composed into
// the temporal pass, the light pass, which reads it for the near cover source (`key_cover_near`,
// sky_light.wgsl), and the sun term's pass, after `common.wgsl`, `hitrec.wgsl` and
// `sun_term.wgsl`.
//
// The march has two parts. The near part reads the near map inside the window's footprint: the
// coarse march's COLUMN_KEY_STEPS distances to COLUMN_KEY_D1 with its refinement, then
// COLUMN_KEY_FAR_STEPS more of the same series, each holding the tallest top of its whole span
// (`span_tallest`) at the distance the ray enters that top's map cell (`column_descend`). The
// levels part reads the finest clip level that holds each point outside the footprint, by the same
// distances, and ends lit where no level holds one or at the far limit. A near map cell's term
// walks both parts, a level's cell the levels part alone (`key_levels_tan` holding the near
// footprint's points). A face whose key comes from a traced source of the near window (a ray that
// ends at the window's face, the record) is multiplied by the levels part's visibility
// (`key_levels_visibility`); the horizon at a hit is its cell's term (`term_key_visibility`).

// How far a seed's column test (`column_estimate`, pair.wgsl) and the key light's horizon lift
// the hit along the face normal, in voxels: past the column map's cell, so the point is not
// read in the wall's own cell (whose top is the wall's).
const SEED_LIFT: f32 = f32(COLUMN_CELL) + 0.5;

// The key light's horizon over the column map (ADR-0079, `key_near_tan`): the coarse
// march's distances, COLUMN_KEY_STEPS of them in a geometric series from COLUMN_KEY_D0 to
// COLUMN_KEY_D1 voxels, and the most cells the refinement walks inside one of its intervals.
const COLUMN_KEY_STEPS: u32 = 12u;
const COLUMN_KEY_D0: f32 = 4.0;
const COLUMN_KEY_D1: f32 = 512.0;
const COLUMN_KEY_REFINE: u32 = 8u;

// The march's distances past COLUMN_KEY_D1: this many more of the series, to 11 212 voxels.
const COLUMN_KEY_FAR_STEPS: u32 = 7u;
// A far step's span is walked in boxes of its length over this, rounded down to a power of two
// (at most one tile's texel, a clip chunk column), at most COLUMN_SPAN_BOXES of them; each level
// of the descent reads at most COLUMN_DESCENT_BOXES.
const COLUMN_SPAN_PARTS: f32 = 4.0;
const COLUMN_SPAN_BOXES: u32 = 32u;
const COLUMN_DESCENT_BOXES: u32 = 4u;
// The column tiles' mips (`gpu_world::COLUMN_MIPS`): 32 texels a tile's edge down to one.
const COLUMN_MIPS: u32 = 6u;

// The sun term's accumulator (far_sun.wgsl): while `term_note` is on, every top the walk reads
// at entry distance `t` (`horizon_note`) raises `term_z` to `h - t tan e` (`term_tan_e`) where
// `t` is past the walk's origin, and the largest tangent's top sets `term_d`, its distance. The
// walk's answers do not change with it.
var<private> term_note: bool = false;
var<private> term_tan_e: f32 = 0.0;
var<private> term_tan: f32 = -3.0e38;
var<private> term_d: f32 = 1.0;
var<private> term_z: f32 = -3.0e38;

// Notes a top of height `h` read at entry distance `t` with tangent `tan_v` (`term_note`).
fn horizon_note(h: f32, t: f32, tan_v: f32) {
    if (!term_note) {
        return;
    }
    if (tan_v > term_tan) {
        term_tan = tan_v;
        term_d = t;
    }
    if (t > 0.0) {
        term_z = max(term_z, h - t * term_tan_e);
    }
}

// The column map's height (the top voxel's z plus 1) over map cell `c` (global cell
// coordinates, COLUMN_CELL voxels an edge): -1e9 where the column holds no opaque voxel, and
// 3e38 outside the window's footprint, which the march reads as its end.
fn column_cell_height(c: vec2<i32>) -> f32 {
    let x = c * COLUMN_CELL;
    let lo = params.window_min.xy * 64;
    let hi = (params.window_min.xy + params.window_size.xy) * 64;
    if (any(x < lo) || any(x >= hi)) {
        return 3.0e38;
    }
    let k = x >> vec2<u32>(6u);
    let w = params.window_size.xy;
    let tile = ((k % w) + w) % w;
    let top = textureLoad(column_map, tile * COLUMN_CELLS + (x - k * 64) / COLUMN_CELL, 0).x;
    return column_height(top);
}

// The ray parameter at which a horizontal ray from `q` along unit `u` enters map cell `c`
// (the larger of the axes' near-plane crossings; an axis `u` does not move along is entered
// at -3e38).
fn column_cell_entry(q: vec2<f32>, u: vec2<f32>, c: vec2<i32>) -> f32 {
    let lo = vec2<f32>(c * COLUMN_CELL);
    let near = select(lo + f32(COLUMN_CELL), lo, u > vec2<f32>(0.0));
    let t = select(vec2<f32>(-3.0e38), (near - q) / u, abs(u) > vec2<f32>(1.0e-6));
    return max(t.x, t.y);
}

// The horizon's tangent over the column map's tops from point `q` along horizontal unit `u`
// (ADR-0079's walk; `horizon.rs` mirrors it): the largest `(height - q.z) / t` over the map
// cells along `u`, `t` the distance at which the ray from `q` enters the cell (so a box
// heightfield's edge stands where its cell begins): the cell at each of the coarse march's
// distances, then every cell (at most COLUMN_KEY_REFINE) of the one interval between two of
// those distances whose far cell's height over its near end's distance is largest. A cell
// outside the window's footprint ends the march (the rest is open); a column with no opaque
// voxel casts nothing. -3e38 where no cell was read. With `skip_out` a coarse distance outside
// the footprint is passed over instead (the key light's march, whose point may lie outside and
// whose ray may enter it later); the refinement still ends there.
fn column_horizon_tan(q: vec3<f32>, u: vec2<f32>, skip_out: bool) -> f32 {
    var tan_h = -3.0e38;
    let ratio = column_key_ratio();
    var d = COLUMN_KEY_D0;
    var d_prev = f32(COLUMN_CELL);
    var best = -3.0e38;
    var seg = vec2<f32>(0.0, -1.0);
    for (var k = 0u; k < COLUMN_KEY_STEPS; k++) {
        let c = vec2<i32>(floor((q.xy + u * d) / f32(COLUMN_CELL)));
        let h = column_cell_height(c);
        if (h > 1.0e38) {
            if (!skip_out) {
                break;
            }
        } else {
            let entry = column_cell_entry(q.xy, u, c);
            let t = max(entry, 0.5);
            let tan_c = (h - q.z) / t;
            horizon_note(h, entry, tan_c);
            tan_h = max(tan_h, tan_c);
            let score = (h - q.z) / d_prev;
            if (score > best) {
                best = score;
                seg = vec2<f32>(d_prev, d);
            }
        }
        d_prev = d;
        d *= ratio;
    }
    // The refinement: the interval's cells in order, from the one holding its start.
    if (seg.y > seg.x) {
        var c = vec2<i32>(floor((q.xy + u * seg.x) / f32(COLUMN_CELL)));
        let s = vec2<i32>(sign(u));
        for (var i = 0u; i < COLUMN_KEY_REFINE; i++) {
            let t = column_cell_entry(q.xy, u, c);
            if (t >= seg.y) {
                break;
            }
            let h = column_cell_height(c);
            if (h > 1.0e38) {
                break;
            }
            if (t > 0.5) {
                let tan_c = (h - q.z) / t;
                horizon_note(h, t, tan_c);
                tan_h = max(tan_h, tan_c);
            }
            // The next cell: across the face the ray leaves through first.
            let far = vec2<f32>(c * COLUMN_CELL) + select(vec2<f32>(0.0), vec2<f32>(f32(COLUMN_CELL)), u > vec2<f32>(0.0));
            let tx = select(vec2<f32>(3.0e38), (far - q.xy) / u, abs(u) > vec2<f32>(1.0e-6));
            c += select(vec2<i32>(0, s.y), vec2<i32>(s.x, 0), tx.x <= tx.y);
        }
    }
    return tan_h;
}

// The coarse march's ratio of one distance to the next.
fn column_key_ratio() -> f32 {
    return pow(COLUMN_KEY_D1 / COLUMN_KEY_D0, 1.0 / f32(COLUMN_KEY_STEPS - 1u));
}

// Whether point `q` lies under its own map cell's top: inside the heightfield.
fn under_own_column(q: vec3<f32>) -> bool {
    let own = column_cell_height(vec2<i32>(floor(q.xy / f32(COLUMN_CELL))));
    return own < 1.0e38 && own > q.z;
}

// A square of columns a top was read over: its lowest corner and edge in voxels, and its height
// (`column_height`); 3e38 where no map holds it.
struct ColumnBox {
    lo: vec2<i32>,
    size: i32,
    h: f32,
};

// The near map's box of edge `size` (a power of two, held to COLUMN_CELL to a chunk's 64)
// holding column `x`, which lies inside the footprint: its tile's mip of that edge.
fn near_box(x: vec2<i32>, size: i32) -> ColumnBox {
    let s = clamp(size, COLUMN_CELL, 64);
    let m = firstTrailingBit(u32(s)) - 1u;
    let k = x >> vec2<u32>(6u);
    let w = params.window_size.xy;
    let tile = ((k % w) + w) % w;
    let local = (x - k * 64) / s;
    let top = textureLoad(column_map, tile * (COLUMN_CELLS >> m) + local, i32(m)).x;
    return ColumnBox(k * 64 + local * s, s, column_height(top));
}

// Whether level `k`'s tile at wrapped column `tile` carries the absent mark
// (`GpuWorld::flush_far`): a clip chunk of its column that the level holds at rest is not
// mirrored. The marks follow the levels' table entries in `chunk_table`, W^2 a level.
fn level_marked(k: u32, tile: vec2<i32>) -> bool {
    let w = far.window;
    let at = far.table_base + 3u * u32(w * w * w) + (k - 1u) * u32(w * w) + u32(tile.x + w * tile.y);
    return chunk_table[at] != 0u;
}

// Level `k`'s box of edge `size` (a power of two, held to the level's map cell of two level
// cells to its clip chunk's edge) holding column `x`, which its window holds.
fn level_read(k: u32, x: vec2<i32>, size: i32) -> ColumnBox {
    let chunk = x >> vec2<u32>(6u + k);
    let s = clamp(size, COLUMN_CELL << k, 64 << k);
    let m = firstTrailingBit(u32(s)) - (k + 1u);
    let w = far.window;
    let tile = ((chunk % w) + w) % w;
    let base = chunk << vec2<u32>(6u + k);
    let local = (x - base) / s;
    let top = textureLoad(level_columns, tile * (COLUMN_CELLS >> m) + local, i32(k - 1u), i32(m)).x;
    return ColumnBox(base + local * s, s, column_height(top));
}

// The finest clip level's box of edge `size` holding column `x` ([`level_read`]). A level
// holds `x` where its window does, but a level whose tile there carries the absent mark is
// passed over for the next coarser level whose window holds `x` (ADR-0119's Outcome); with
// none, the marked level is read. The coarsest level is read as it is. Height 3e38 where no
// level holds `x`.
fn level_box(x: vec2<i32>, size: i32) -> ColumnBox {
    var marked = 0u;
    for (var k = 1u; k <= far.levels; k++) {
        let chunk = x >> vec2<u32>(6u + k);
        let rel = chunk - clip_min(k).xy;
        if (any(rel < vec2<i32>(0)) || any(rel >= vec2<i32>(far.window))) {
            continue;
        }
        let w = far.window;
        if (k < far.levels && level_marked(k, ((chunk % w) + w) % w)) {
            if (marked == 0u) {
                marked = k;
            }
            continue;
        }
        return level_read(k, x, size);
    }
    if (marked != 0u) {
        return level_read(marked, x, size);
    }
    return ColumnBox(x, size, 3.0e38);
}

// The box holding column `x` from the near map (`near`) or the clip levels.
fn column_box(x: vec2<i32>, size: i32, near: bool) -> ColumnBox {
    if (near) {
        return near_box(x, size);
    }
    return level_box(x, size);
}

// The ray parameters at which a horizontal ray from `q` along unit `u` enters and leaves the
// rectangle `[lo, hi)` (an axis `u` does not move along spans the whole line).
fn ray_rect(q: vec2<f32>, u: vec2<f32>, lo: vec2<f32>, hi: vec2<f32>) -> vec2<f32> {
    let moves = abs(u) > vec2<f32>(1.0e-6);
    let t0 = select(vec2<f32>(-3.0e38), (select(hi, lo, u > vec2<f32>(0.0)) - q) / u, moves);
    let t1 = select(vec2<f32>(3.0e38), (select(lo, hi, u > vec2<f32>(0.0)) - q) / u, moves);
    return vec2<f32>(max(t0.x, t0.y), min(t1.x, t1.y));
}

// [`ray_rect`] of box `b`.
fn box_span(q: vec2<f32>, u: vec2<f32>, b: ColumnBox) -> vec2<f32> {
    let lo = vec2<f32>(b.lo);
    return ray_rect(q, u, lo, lo + f32(b.size));
}

// The column a ray from `q` along `u` stands over just past parameter `t`.
fn column_at(q: vec2<f32>, u: vec2<f32>, t: f32) -> vec2<i32> {
    return vec2<i32>(floor(q + u * (t + 0.01)));
}

// Set by `span_tallest` where a point of its span lies in no clip level: the levels part ends.
var<private> column_ended: bool = false;

// The tallest box (the nearer of equal ones) a horizontal ray from `q` along `u` crosses
// between parameters `a` and `b`, boxes of edge `size` from the near map (`near`) or the clip
// levels; height -3e38 where none was read. A point in no clip level sets `column_ended` and
// ends the walk.
fn span_tallest(q: vec2<f32>, u: vec2<f32>, a: f32, b: f32, size: i32, near: bool) -> ColumnBox {
    var best = ColumnBox(vec2<i32>(0), 0, -3.0e38);
    var t = a;
    for (var i = 0u; i < COLUMN_SPAN_BOXES && t < b; i++) {
        let bx = column_box(column_at(q, u, t), size, near);
        if (bx.h > 1.0e38) {
            column_ended = true;
            break;
        }
        if (bx.h > best.h) {
            best = bx;
        }
        t = max(box_span(q, u, bx).y, t + 0.01);
    }
    return best;
}

// Box `top`'s finest map cell holding its top along the ray from `q` along `u`: at each level
// the tallest (the nearer of equal) of the boxes of half the edge the ray crosses inside it,
// down to the source's map cell. A box whose top lies off the ray's path gives the tallest on
// it.
fn column_descend(q: vec2<f32>, u: vec2<f32>, top: ColumnBox, near: bool) -> ColumnBox {
    var bx = top;
    for (var level = 0u; level < 8u; level++) {
        let s = bx.size / 2;
        if (s < COLUMN_CELL) {
            break;
        }
        let r = box_span(q, u, bx);
        var best = ColumnBox(vec2<i32>(0), 0, -3.0e38);
        var t = max(r.x, 0.0);
        for (var i = 0u; i < COLUMN_DESCENT_BOXES && t < r.y; i++) {
            let c = column_box(column_at(q, u, t), s, near);
            if (c.h < 1.0e38 && c.size < bx.size && c.h > best.h) {
                best = c;
            }
            t = max(box_span(q, u, c).y, t + 0.01);
        }
        if (best.size == 0) {
            break;
        }
        bx = best;
    }
    return bx;
}

// The tangent of box `b`'s top from `q` along `u`, at the distance the ray enters it.
fn box_tan(q: vec3<f32>, u: vec2<f32>, b: ColumnBox) -> f32 {
    let entry = box_span(q.xy, u, b).x;
    let tan_b = (b.h - q.z) / max(entry, 0.5);
    horizon_note(b.h, entry, tan_b);
    return tan_b;
}

// A far step's box edge for a span of length `len`: `len / COLUMN_SPAN_PARTS` rounded down to
// a power of two, at least a map cell.
fn span_size(len: f32) -> i32 {
    let s = u32(max(len / COLUMN_SPAN_PARTS, f32(COLUMN_CELL)));
    return i32(1u << firstLeadingBit(s));
}

// The tallest top's tangent over the span `[a, b]` of a far step (`span_tallest`,
// `column_descend`), from the near map or the levels; -3e38 where none was read.
fn span_tan(q: vec3<f32>, u: vec2<f32>, a: f32, b: f32, len: f32, near: bool) -> f32 {
    if (a >= b) {
        return -3.0e38;
    }
    let top = span_tallest(q.xy, u, a, b, span_size(len), near);
    if (top.size == 0) {
        return -3.0e38;
    }
    return box_tan(q, u, column_descend(q.xy, u, top, near));
}

// The near part's tangent from `q` along `u`: the coarse march and its refinement over the near
// map (`column_horizon_tan`, its distances outside the footprint passed over), then the far
// steps' spans inside the footprint.
fn key_near_tan(q: vec3<f32>, u: vec2<f32>) -> f32 {
    var tan_h = column_horizon_tan(q, u, true);
    let f = near_footprint();
    let foot = ray_rect(q.xy, u, vec2<f32>(f.xy), vec2<f32>(f.zw));
    let ratio = column_key_ratio();
    var d_prev = COLUMN_KEY_D1;
    for (var k = 0u; k < COLUMN_KEY_FAR_STEPS; k++) {
        let d = d_prev * ratio;
        if (d_prev >= foot.y) {
            break;
        }
        tan_h = max(tan_h, span_tan(q, u, max(d_prev, foot.x), min(d, foot.y), d - d_prev, true));
        d_prev = d;
    }
    return tan_h;
}

// The levels part's tangent from `q` along `u`: the coarse march's points on the finest level
// holding each, then the far steps' spans; with `skip_near` only those outside the near footprint
// (the near part reads inside it). It ends where no level holds a point, or past the far limit.
// -3e38 with no level placed.
fn key_levels_tan(q: vec3<f32>, u: vec2<f32>, skip_near: bool) -> f32 {
    var tan_h = -3.0e38;
    if (far.levels == 0u) {
        return tan_h;
    }
    let ratio = column_key_ratio();
    var d = COLUMN_KEY_D0;
    for (var k = 0u; k < COLUMN_KEY_STEPS; k++) {
        let x = vec2<i32>(floor(q.xy + u * d));
        d *= ratio;
        if (skip_near && in_near(x)) {
            continue;
        }
        let bx = level_box(x, COLUMN_CELL);
        if (bx.h > 1.0e38) {
            return tan_h;
        }
        tan_h = max(tan_h, box_tan(q, u, bx));
    }
    let f = near_footprint();
    var foot = ray_rect(q.xy, u, vec2<f32>(f.xy), vec2<f32>(f.zw));
    if (!skip_near || foot.x >= foot.y) {
        foot = vec2<f32>(3.0e38);
    }
    column_ended = false;
    var d_prev = COLUMN_KEY_D1;
    for (var k = 0u; k < COLUMN_KEY_FAR_STEPS && d_prev < far.switch_t.w; k++) {
        let d = min(d_prev * ratio, far.switch_t.w);
        let len = d - d_prev;
        // The span less the footprint: before it, then past it.
        tan_h = max(tan_h, span_tan(q, u, d_prev, min(d, foot.x), len, false));
        if (column_ended) {
            break;
        }
        tan_h = max(tan_h, span_tan(q, u, max(d_prev, foot.y), d, len, false));
        if (column_ended) {
            break;
        }
        d_prev = d_prev * ratio;
    }
    return tan_h;
}

// The key light's horizontal direction and the tangent of its elevation (x, y: unit `u`; z:
// `tan e`).
fn key_flat() -> vec3<f32> {
    let l = sky.key_dir;
    let flat = length(l.xy);
    let u = select(vec2<f32>(1.0, 0.0), l.xy / flat, flat > 1.0e-6);
    return vec3<f32>(u, l.z / max(flat, 1.0e-6));
}

// The visibility of the key light's disc over a horizon of tangent `tan_h`:
// `clamp((tan e - tan h) / (2 tan r) + 1/2, 0, 1)`, `e` the sun's elevation, `r` the disc's
// radius: 1 above every top, 0 under one, the disc's width of ramp between.
fn key_over(tan_h: f32) -> f32 {
    return key_over_wide(tan_h, 0.0);
}

// `key_over` with its ramp widened by `widen` (a tangent): the sun term's filter over a cell.
fn key_over_wide(tan_h: f32, widen: f32) -> f32 {
    let r = max(tan(sky.key_radius), 1.0e-4);
    return clamp((key_flat().z - tan_h) / (2.0 * r + widen) + 0.5, 0.0, 1.0);
}

// The key light's visibility at a hit `p` with face normal `nf` whose column holds no computed
// cell in layer `first` or a coarser one (`store_own_visibility`, `lit_read`): the horizon walk
// that cell's own pass takes (far_sun.wgsl; a near cell both parts, a level's cell the levels
// part), from the hit half a voxel off its face and lifted as the pass lifts a cell's top, its
// ramp widened by the cell over the horizon's distance as there. With no key light over the
// horizon (no sky, or the key set) nothing walks: `lit_read`'s cosine answers there, and
// `term_key_visibility` answers 0 before it reads the store.
fn key_walk_visibility(p: vec3<f32>, nf: vec3<f32>, first: u32) -> f32 {
    if (first > 0u) {
        return key_walk_levels_visibility(p, nf, first);
    }
    if (sky.key_dir.z <= 0.0) {
        return 1.0;
    }
    let q = key_walk_from(p, nf, f32(COLUMN_CELL));
    let note = key_walk_begin();
    let tan_h = max(key_near_tan(q, key_flat().xy), key_levels_tan(q, key_flat().xy, true));
    term_note = note;
    return key_walk_over(tan_h, f32(COLUMN_CELL));
}

// `key_walk_visibility` for a level's cell (`first` 1 to 3): the levels part alone, so a pass
// that reads level hits only carries no near walk.
fn key_walk_levels_visibility(p: vec3<f32>, nf: vec3<f32>, first: u32) -> f32 {
    if (sky.key_dir.z <= 0.0) {
        return 1.0;
    }
    let edge = f32(COLUMN_CELL << first);
    let q = key_walk_from(p, nf, edge);
    let note = key_walk_begin();
    let tan_h = key_levels_tan(q, key_flat().xy, false);
    term_note = note;
    return key_walk_over(tan_h, edge);
}

// The walk's start for a hit `p` with face normal `nf` in a cell of `edge` voxels: half a voxel
// off its face and lifted as the pass lifts a cell's top.
fn key_walk_from(p: vec3<f32>, nf: vec3<f32>, edge: f32) -> vec3<f32> {
    return vec3<f32>(p.xy + nf.xy * 0.5, p.z + edge + 0.5);
}

// Resets the walk's notes (`term_*`) and returns `term_note` as it was, for the caller to put
// back.
fn key_walk_begin() -> bool {
    let note = term_note;
    term_note = true;
    term_tan_e = key_flat().z;
    term_tan = -3.0e38;
    term_d = 1.0;
    return note;
}

// The visible fraction over the horizon `tan_h`, the ramp widened by a cell of `edge` voxels
// over the horizon's distance (`term_d`).
fn key_walk_over(tan_h: f32, edge: f32) -> f32 {
    return key_over_wide(tan_h, edge * key_flat().z / max(term_d, edge));
}

// The key light's visibility from the prefiltered store (ADR-0112) at a hit `p` with face
// normal `nf`, its column read from layer `first` (0 the near map, k level k) or the next
// coarser computed one: its own face's visible fraction (`store_own_visibility`). 0 where the
// sun is at or under the horizon.
fn term_key_visibility(p: vec3<f32>, nf: vec3<f32>, first: u32) -> f32 {
    if (sky.key_dir.z <= 0.0) {
        return 0.0;
    }
    return store_own_visibility(p, nf, first);
}

// The column horizon of a cube face's hit `p` with face normal `nf` inside the near window: its
// near map cell's store (`term_key_visibility`).
fn key_horizon_at(p: vec3<f32>, nf: vec3<f32>) -> f32 {
    return term_key_visibility(p, nf, 0u);
}

// The levels part's visibility at a near face's hit `p` with face normal `nf`, lifted
// SEED_LIFT: what multiplies a key source of the near window (`key_levels_tan`). 1 with no level
// placed or the sun down (the near source reads that).
fn key_levels_visibility(p: vec3<f32>, nf: vec3<f32>) -> f32 {
    if (far.levels == 0u || sky.key_dir.z <= 0.0) {
        return 1.0;
    }
    return key_over(key_levels_tan(p + nf * SEED_LIFT, key_flat().xy, true));
}
