// The visibility pair (ADR-0070) of the temporal pass: its running means, the no-ray value's
// fade, the sky term's source words, the held dig boxes' voxel test and the held dig value, the
// history's agreement tests and the store's light over the far ramp. Compiled after
// `sky.wgsl` and `edits.wgsl` and before `temporal.wgsl`, whose uniforms (`params`, `sky`),
// bindings (`store`, `edits`, `counters`), private `stair_w` and helpers (`above_column`, the
// store's readers) it uses.

// The visibility pair (ADR-0070). The short mean's frames, and the age past which a sample is
// clamped.
const SKY_SHORT: f32 = 8.0;
// A sample is clamped at this many times the larger of the long and short means (Plan 0086's
// readings log, Phase 1: the smallest integer that leaves every pixel of a hit rate over 0.3
// unclamped).
const FIREFLY_K: f32 = 4.0;
// The band about the long mean the short mean stays in: this many binomial standard deviations
// of an 8-frame mean at the long mean's rate, plus SKY_BAND_EPS (a half's rounding and a
// still pixel's drift).
const SKY_BAND_SIGMAS: f32 = 3.0;
const SKY_BAND_EPS: f32 = 0.02;
// The band's variance is at least a rate of P_MIN's, so a pair at 0 or 1 (a seed, or a
// settled pixel at the extremes) is not the band's degenerate point: one disagreeing sample
// (1 / SKY_SHORT) stays inside it, two in a row leave it.
const P_MIN: f32 = 0.02;
// Out of the band the age falls to SKY_SHORT times the band over the distance, at least this.
const SKY_FALL_MIN: f32 = 2.0;
// The samples a reset pair's seed counts as: the next sample blends at `1 / (SEED_AGE + 1)`,
// past SKY_SHORT, so the firefly clamp holds from the frame after the reset.
const SEED_AGE: f32 = 8.0;
// The samples a reset pair's seed counts as where it is the column's answer (no record): a
// coarse prior that does not resolve a hole narrower than the column map's cell, so the
// samples outweigh it sooner.
const SEED_COLUMN: f32 = 2.0;

// A reset pair's seed with no record: the column map's answer (ADR-0070's sky rule) at hit `p`
// lifted SEED_LIFT voxels along `n` into the air the face looks into, 1 above its column's
// top of solid, else 0.
fn column_estimate(p: vec3<f32>, n: vec3<f32>) -> f32 {
    if (COUNT_STORE) {
        atomicAdd(&counters[9], 1u);
    }
    return select(0.0, 1.0, above_column(p + n * SEED_LIFT));
}

// The far estimate where no record answers (ADR-0084, `Lighting::key_cover`), its source
// (KEY_SRC_HORIZON) in y: the column horizon at hit `p` with face normal `nf`
// (`key_horizon_at`), or, where the light pass read a near cover answer (`near`, from
// `key_cover_near`, already the larger of the horizon and its ray; -1 where it read none), that
// answer.
fn key_cover_far(p: vec3<f32>, nf: vec3<f32>, near: f32) -> vec2<f32> {
    if (near >= 0.0) {
        return vec2<f32>(near, f32(KEY_SRC_HORIZON));
    }
    return vec2<f32>(key_horizon_at(p, nf), f32(KEY_SRC_HORIZON));
}

// The key slot (the pair's g) at a pixel where the light pass cast no key ray holds the far
// estimate tagged by its source, so the next frame tells a source's switch from the source's
// own motion; a cast pixel's g is the ray's running mean, in 0 to 1 (atrous.wgsl pools it).
// A record's value `v` is stored as `KEY_TAG_RECORD - v` (-2 to -1), the horizon's as
// `KEY_TAG_HORIZON + v` (2 to 3), a value in a landing's fade as `KEY_TAG_FADE + v` (4 to 5).
// A reprojected slot between the ranges (taps of two kinds blended) reads as no history.
const KEY_TAG_RECORD: f32 = -1.0;
const KEY_TAG_HORIZON: f32 = 2.0;
const KEY_TAG_FADE: f32 = 4.0;
const KEY_SRC_MEAN: u32 = 0u;
const KEY_SRC_RECORD: u32 = 1u;
const KEY_SRC_HORIZON: u32 = 2u;
const KEY_SRC_FADE: u32 = 3u;
const KEY_SRC_NONE: u32 = 4u;

// Slot `y`'s value in x and its source (`KEY_SRC_*`, as f32) in y; KEY_SRC_NONE between ranges.
fn key_slot_decode(y: f32) -> vec2<f32> {
    let e = 1.0 / 512.0;
    if (y >= -e && y <= 1.0 + e) {
        return vec2<f32>(clamp(y, 0.0, 1.0), f32(KEY_SRC_MEAN));
    }
    if (y >= -2.0 - e && y <= -1.0 + e) {
        return vec2<f32>(clamp(KEY_TAG_RECORD - y, 0.0, 1.0), f32(KEY_SRC_RECORD));
    }
    if (y >= KEY_TAG_HORIZON - e && y <= KEY_TAG_HORIZON + 1.0 + e) {
        return vec2<f32>(clamp(y - KEY_TAG_HORIZON, 0.0, 1.0), f32(KEY_SRC_HORIZON));
    }
    if (y >= KEY_TAG_FADE - e && y <= KEY_TAG_FADE + 1.0 + e) {
        return vec2<f32>(clamp(y - KEY_TAG_FADE, 0.0, 1.0), f32(KEY_SRC_FADE));
    }
    return vec2<f32>(0.0, f32(KEY_SRC_NONE));
}

// The slot of value `v` from source `src` (KEY_SRC_RECORD, _HORIZON or _FADE).
fn key_slot_encode(v: f32, src: u32) -> f32 {
    if (src == KEY_SRC_RECORD) {
        return KEY_TAG_RECORD - v;
    }
    return select(KEY_TAG_FADE, KEY_TAG_HORIZON, src == KEY_SRC_HORIZON) + v;
}

// The far key value shown at a pixel with no key ray and the slot it leaves (ADR-0079's
// landing fade, rule 3's form): `t` the far estimate this frame from `src` (KEY_SRC_RECORD or
// _HORIZON), `hy` the reprojected slot, `accepted` whether the history is taken. A pixel whose
// history is not taken, or whose slot was the same source's, shows `t` at once (the source's
// own value follows the hit); a slot of the other source, or one in a fade, moves toward `t`
// by at most 1 / FADE_F a frame, so a landing is one monotonic fade within FADE_F frames; a
// cast pixel's mean hands over at once under the blend (the band already showed the far
// value at its end) and fades under LIGHTING_KEY_STEP. LIGHTING_HOOK_NO_FADE shows `t` at
// once. Returns the value and the slot.
fn key_far_fade(t: f32, src: u32, hy: f32, accepted: bool) -> vec2<f32> {
    let steady = vec2<f32>(t, key_slot_encode(t, src));
    if (!accepted || (params.lighting & LIGHTING_HOOK_NO_FADE) != 0u) {
        return steady;
    }
    let prev = key_slot_decode(hy);
    let was = u32(prev.y);
    if (was == KEY_SRC_NONE || was == src
        || (was == KEY_SRC_MEAN && (params.lighting & LIGHTING_KEY_STEP) == 0u)
        || abs(t - prev.x) <= FADE_EPS) {
        return steady;
    }
    let x = prev.x + clamp(t - prev.x, -1.0 / FADE_F, 1.0 / FADE_F);
    if (abs(t - x) <= FADE_EPS) {
        return steady;
    }
    return vec2<f32>(x, key_slot_encode(x, KEY_SRC_FADE));
}

// The visibility pair after sample `s` (the sky rays' share this frame) on history `hp`
// (`accepted`: the direct part's taps agreed and nothing resets it), its cap `sky.sky_history`.
// A reset pair holds the estimate `e` alone in both means at age `seed_age` (SEED_AGE for a
// record's value, SEED_COLUMN for the column's); this frame's sample joins from the next frame.
fn pair_step(s: f32, hp: vec4<f32>, accepted: bool, e: f32, seed_age: f32) -> vec4<f32> {
    let age = floor(hp.w + 0.5);
    if (!accepted || age < 1.0 || (params.lighting & LIGHTING_SKY_CHANGED) != 0u) {
        return vec4<f32>(e, 0.0, e, seed_age);
    }
    let cap = f32(max(sky.sky_history, 1u));
    let n0 = min(age + 1.0, cap);
    let b = hp.z + (s - hp.z) / min(n0, SKY_SHORT);
    let r = hp.x;
    let in_band = abs(b - r) <= sky_band(r);
    var sc = s;
    if (n0 > SKY_SHORT && (params.lighting & LIGHTING_HOOK_NO_CLAMP) == 0u) {
        sc = min(s, FIREFLY_K * max(r, b));
    }
    var n = n0;
    if (!in_band) {
        n = min(n, max(SKY_FALL_MIN, floor(SKY_SHORT * sky_band(r) / abs(b - r))));
    }
    return vec4<f32>(r + (sc - r) / n, 0.0, b, n);
}

// The band about a mean `g` of binary samples (`pair_step`'s, with SKY_BAND_SIGMAS above).
fn sky_band(g: f32) -> f32 {
    return SKY_BAND_SIGMAS * sqrt(max(g * (1.0 - g), P_MIN * (1.0 - P_MIN)) / SKY_SHORT)
        + SKY_BAND_EPS;
}

// The frames of a no-ray value's fade (rule 3's F, ADR-0046's FADE), and the samples a reset
// pair seeded from a stale record counts under LIGHTING_HOOK_SEED_STALE_F.
const FADE_F: f32 = 16.0;

// The key light's visibility mean after sample `s` on history `g`, which holds `age` samples
// (the direct part's history age; `reset`: the history is not taken): over `age + 1` samples,
// as the direct part blends, capped at `key_history`. With a fresh baked value `seed` (0 to 1;
// negative for none, ADR-0079) a reset mean starts from the seed instead of the sample, and
// the seed counts as SEED_AGE samples of the mean from then on (a pixel whose record landed
// after its reset is counted the same). On the sky-change bit the sample restarts it: the
// record predates the jump.
fn key_mean(s: f32, g: f32, age: f32, reset: bool, seed: f32) -> f32 {
    if ((params.lighting & LIGHTING_SKY_CHANGED) != 0u) {
        return s;
    }
    if (reset) {
        return select(s, seed, seed >= 0.0);
    }
    let seeded = select(0.0, SEED_AGE, seed >= 0.0);
    let n = clamp(age + 1.0 + seeded, 1.0, f32(max(sky.key_history, 1u)));
    return g + (s - g) / n;
}

// The no-ray value's fade (ADR-0076 rule 3, one fade of FADE_F frames for every source): a
// pixel where no sky ray was cast shows its source's visibility `t` (a record, its chunk's
// summary, the column) through its pair's x. Where its history `hp` is taken (`accepted`) and
// x differs from `t` by more than FADE_EPS, x ramps to `t` linearly over FADE_F frames, the
// frames left in the pair's w past the cap `cap`; a target that moves mid-ramp is reached by
// the same frame. A reset pixel shows `t` at once. Returns x and w.
fn no_ray_fade(t: f32, hp: vec4<f32>, accepted: bool, cap: f32) -> vec2<f32> {
    if (!accepted || (params.lighting & LIGHTING_HOOK_NO_FADE) != 0u) {
        return vec2<f32>(t, cap);
    }
    let left = clamp(floor(hp.w - cap + 0.5), 0.0, FADE_F);
    let x = clamp(hp.x, 0.0, 1.0);
    if (left < 1.0) {
        if (abs(t - x) <= FADE_EPS) {
            return vec2<f32>(t, cap);
        }
        return vec2<f32>(x + (t - x) / FADE_F, cap + FADE_F - 1.0);
    }
    return vec2<f32>(x + (t - x) / left, cap + left - 1.0);
}

// A no-ray value's change under this is not faded: a stored byte's rounding.
const FADE_EPS: f32 = 1.0 / 255.0;

// The sky term's source at a hit, a reading's word (COUNT_STORE only), added to the moments'
// w as `source / 32` (`source_fraction`): every reader of that w compares it against 0.5, 1.5
// or KIND_PASSES - 0.5, which a fraction under 0.5 leaves as it was. SOURCE_NONE: no store face, an entity or
// the sky off; RECORD: the face's own cell holds a fresh record (no ray); RECORD_STALE: it
// holds one marked stale (the ray cast); OWN_SUMMARY and COLUMN: no record, the prior's value
// from the chunk's own summary or the column held (`store_sky_fallback`; no ray); NO_VALUE: no
// record and no prior's value (the ray cast); MISMATCH: a prior's value where the ray was cast;
// LEVEL1, LEVEL2 and HORIZON: the held no-record value from that step of its chain
// (`no_record_value`; no ray). Words 7 and 11 are unused.
const SOURCE_NONE: u32 = 0u;
const SOURCE_RECORD: u32 = 1u;
const SOURCE_RECORD_STALE: u32 = 2u;
const SOURCE_OWN_SUMMARY: u32 = 3u;
const SOURCE_COLUMN: u32 = 4u;
const SOURCE_NO_VALUE: u32 = 5u;
const SOURCE_MISMATCH: u32 = 6u;
const SOURCE_LEVEL1: u32 = 8u;
const SOURCE_LEVEL2: u32 = 9u;
const SOURCE_HORIZON: u32 = 10u;
// The divisor of the word in the moments' w (`source_fraction`).
const SOURCE_SCALE: f32 = 32.0;

// The source word of face `face` of voxel `v` at hit `p` with face normal `nf`: `record` its
// own cell holds a record, `chained` the prior gave a value, `ray` the light pass cast the sky
// ray there.
fn sky_source(head: StoreHead, v: vec3<i32>, face: u32, p: vec3<f32>, nf: vec3<f32>, record: bool, chained: bool, ray: bool) -> u32 {
    if (record) {
        return select(SOURCE_RECORD, SOURCE_RECORD_STALE, ray);
    }
    if (chained) {
        if (ray) {
            return SOURCE_MISMATCH;
        }
        if (store_summary_sky(head, v >> vec3<u32>(6u), face).y > 0.0) {
            return SOURCE_OWN_SUMMARY;
        }
        if ((params.lighting & LIGHTING_HOOK_COLUMN_PRIOR) != 0u) {
            return SOURCE_COLUMN;
        }
        return u32(no_record_value(head, v >> vec3<u32>(6u), face, p, nf).y);
    }
    return SOURCE_NO_VALUE;
}

fn source_fraction(source: u32, on_entity: bool) -> f32 {
    if (!COUNT_STORE || on_entity) {
        return 0.0;
    }
    return f32(source) / SOURCE_SCALE;
}

// Whether hit `rec` passes around the a-trous filter (the moments' w plus KIND_PASSES): no ray
// was cast at it this frame, as the light pass casts them (shade.wgsl, light.wgsl). A ray is
// the key light's shadow ray (the visibility sample `vis`'s b at 1), the sky rays (its a) at a
// hit inside level 1's start, a list light's shadow ray (on, with shadows, its term over 0:
// `light_lit`) or a near hit's own emissive sample (one that reads no store, `stored` false).
// A far record's sky rays feed the pair's long mean, which the composite reads as it reads the
// store's light.
fn passes_filter(rec: HitRecord, vis: vec4<f32>, stored: bool) -> bool {
    if (!rec.found) {
        return false;
    }
    let far_rec = rec.level > 0u && !reads_store(rec);
    if (vis.z > 2.0 * KEY_FROM_STORE || (!far_rec && (vis.a > 0.5 || !stored))) {
        return false;
    }
    for (var i = 0u; i < lights.count; i++) {
        let li = lights.l[i];
        if ((li.flags & LIGHT_SHADOWS) != 0u && light_term(li, rec.p, rec.n) > 0.0) {
            return false;
        }
    }
    return true;
}

// The most a covered face's no-record value from summaries reads (`no_record_value`).
const COVER_CAP: f32 = 0.15;

// Whether the no-record face at hit `p` with face normal `nf` holds its value (`no_record_value`)
// with no sky ray (ADR-0118): a face in the open holds. A covered face (its hit lifted SEED_LIFT
// along `nf` under its own column's top, `no_record_value`'s test for the cap) casts the sky ray,
// its pair seeded from the capped value: the column map reads a porous cover as a roof, and the
// ray finds its gaps. A covered face where the light pass draws no sky ray (`drawn` false:
// walk.wgsl's `sky_ray_drawn`, light history off) holds too: no ray finds the gaps there.
// shade.wgsl's `sky_chained` makes the same test.
fn no_record_holds(p: vec3<f32>, nf: vec3<f32>, drawn: bool) -> bool {
    return !drawn || !under_own_column(p + nf * SEED_LIFT);
}

// The record at word `rec`'s sky visibility for `face` in x, with a 1 in y; 0 where its mask
// lacks the direction, it was baked with no sky (VIS_BAKED clear) or is SKY_STALE. `block` is
// the table word, TABLE_COARSE off, of the record's block, whose fade the byte reads through
// (a summary; store_read.wgsl's `store_byte`), or 0 (a parent record).
fn record_sky(block: u32, rec: u32, face: u32) -> vec2<f32> {
    if (((store[rec + 6u] >> (16u + face)) & 1u) == 0u
        || (store[rec + VIS_WORD + 1u] & VIS_BAKED) == 0u
        || (store[rec + VIS_WORD + 1u] & SKY_STALE) != 0u) {
        return vec2<f32>(0.0);
    }
    return vec2<f32>(store_byte(store_fade(block), rec, VIS_WORD, face), 1.0);
}

// The first word of the level-`level` (1 or 2) parent record over chunk `c`
// (`bake::ParentTable`): after the chunk table, level 1 over cells of 2 chunks a side,
// `(size + 1) / 2 + 1` cells a side from the window origin's cell, then level 2 over 4,
// `(size + 3) / 4 + 1`; cells world-aligned. 0 outside the table.
fn parent_record_at(head: StoreHead, c: vec3<i32>, level: u32) -> u32 {
    let first = STORE_TABLE + u32(head.size.x * head.size.y * head.size.z);
    let s1 = ((head.size + vec3<i32>(1)) >> vec3<u32>(1u)) + vec3<i32>(1);
    var base = first;
    var side = s1;
    if (level == 2u) {
        base = first + u32(s1.x * s1.y * s1.z) * BRICK_WORDS;
        side = ((head.size + vec3<i32>(3)) >> vec3<u32>(2u)) + vec3<i32>(1);
    }
    let w = (c >> vec3<u32>(level)) - (head.origin >> vec3<u32>(level));
    if (any(w < vec3<i32>(0)) || any(w >= side)) {
        return 0u;
    }
    return base + u32(w.x + side.x * (w.y + side.y * w.z)) * BRICK_WORDS;
}

// Whether chunk `c` holds a block whose summary is SKY_STALE (a dig's job queued): its faces
// keep the sky ray.
fn summary_stale(head: StoreHead, c: vec3<i32>) -> bool {
    let block = store_table(head, c) & TABLE_FIRST;
    return block != 0u && (store[block + STORE_SUMMARY_AT + VIS_WORD + 1u] & SKY_STALE) != 0u;
}

// The no-record sky visibility (ADR-0103) for face `face` of a voxel of chunk `c` (hit `p`, face
// normal `nf`) in x, its source word (`SOURCE_*`) in y, the chunk's own summary not consulted:
// the level-1 and level-2 parents' records, then the graded horizon (`horizon_sky`). A value from a parent's record is at most
// COVER_CAP where the face is covered (its hit lifted SEED_LIFT along `nf` under its own
// column's top, the test `horizon_sky` makes): a summary is one mean by direction over its
// cell, so a roof's upper face and the floor under it count alike.
fn no_record_value(head: StoreHead, c: vec3<i32>, face: u32, p: vec3<f32>, nf: vec3<f32>) -> vec2<f32> {
    let cap = select(1.0, COVER_CAP, under_own_column(p + nf * SEED_LIFT));
    for (var level = 1u; level <= 2u; level++) {
        let rec = parent_record_at(head, c, level);
        if (rec != 0u) {
            let r = record_sky(0u, rec, face);
            if (r.y > 0.0) {
                return vec2<f32>(min(r.x, cap), f32(SOURCE_LEVEL1 + level - 1u));
            }
        }
    }
    return vec2<f32>(horizon_sky(p, nf), f32(SOURCE_HORIZON));
}

// The graded column horizon (ADR-0103; `horizon.rs` mirrors it): the bake's estimator, the
// cosine-weighted share about face normal `nf` of the directions above the horizontal and
// above the column map's horizon, read on HORIZON_AZIMUTHS azimuths `phi_k = 2 pi k / N` from
// the hit `p` lifted SEED_LIFT voxels along `nf` (`column_horizon_tan`), each azimuth's
// horizon `t_k` (at least 0) standing for its sector of width `2 pi / N`. An up face reads the
// mean of `cos^2 t_k`; a vertical face `sum_k W_k (pi / 4 - t_k / 2 - sin(2 t_k) / 4) / pi`,
// `W_k` the integral of `max(0, cos)` of the azimuth from the face's normal over the sector
// (an azimuth of weight 0 is not walked); a down face, and a lifted point under its own
// column's top, 0.
fn horizon_sky(p: vec3<f32>, nf: vec3<f32>) -> f32 {
    if (nf.z < -0.5) {
        return 0.0;
    }
    let q = p + nf * SEED_LIFT;
    if (under_own_column(q)) {
        return 0.0;
    }
    let up = nf.z > 0.5;
    let n = f32(HORIZON_AZIMUTHS);
    let half = PI / n;
    let phi_n = atan2(nf.y, nf.x);
    var sum = 0.0;
    for (var k = 0u; k < HORIZON_AZIMUTHS; k++) {
        let phi = 2.0 * PI * f32(k) / n;
        var w = 2.0 * half;
        if (!up) {
            // The azimuth from the normal, wrapped to [-pi, pi].
            let d = phi - phi_n - 2.0 * PI * round((phi - phi_n) / (2.0 * PI));
            w = sin(clamp(d + half, -0.5 * PI, 0.5 * PI)) - sin(clamp(d - half, -0.5 * PI, 0.5 * PI));
            if (w <= 1.0e-6) {
                continue;
            }
        }
        let t = max(atan(column_horizon_tan(q, vec2<f32>(cos(phi), sin(phi)), false)), 0.0);
        if (up) {
            sum += w * cos(t) * cos(t) / (2.0 * PI);
        } else {
            sum += w * (0.25 * PI - 0.5 * t - 0.25 * sin(2.0 * t)) / PI;
        }
    }
    return clamp(sum, 0.0, 1.0);
}

// Clip-column height (`top + 1`, `-1e9` for empty/outside) at world column `x`, preferring
// clip level `k_pref` at mip `mip_pref` (falling back to coarser clip levels with matched
// box size). Scalar right-shifts keep NVIDIA Vulkan codegen safe (Plan 0153 Phase 2).
fn far_col_height(k_pref: u32, x: vec2<i32>, mip_pref: u32) -> f32 {
    let w = far.window;
    if (far.levels == 0u || w <= 0) {
        return -1.0e9;
    }
    for (var k = k_pref; k <= far.levels; k++) {
        let cs = 6u + k;
        let chunk = vec2<i32>(x.x >> cs, x.y >> cs);
        let rel = chunk - clip_min(k).xy;
        if (any(rel < vec2<i32>(0)) || any(rel >= vec2<i32>(w))) {
            continue;
        }
        let m = min(mip_pref - min(mip_pref, k - k_pref), 5u);
        let tile = ((chunk % w) + w) % w;
        let base = vec2<i32>(chunk.x << cs, chunk.y << cs);
        let ls = k + 1u + m;
        let local = vec2<i32>((x.x - base.x) >> ls, (x.y - base.y) >> ls);
        let cells = COLUMN_CELLS >> m;
        let top = textureLoad(level_columns, tile * cells + local, i32(k - 1u), i32(m)).x;
        return select(f32(top) + 1.0, -1.0e9, top == -2147483647 - 1);
    }
    return -1.0e9;
}

// Analytic cosine-weighted elevation integral of `(c cos t + nz sin t) cos t` over `[t0, t1]`.
fn far_sector_integral(c: f32, nz: f32, t0: f32, t1: f32) -> f32 {
    if (t1 <= t0) {
        return 0.0;
    }
    let i_c2 = 0.5 * (t1 - t0) + 0.25 * (sin(2.0 * t1) - sin(2.0 * t0));
    let i_sc = 0.5 * (cos(t0) * cos(t0) - cos(t1) * cos(t1));
    return max(c * i_c2 + nz * i_sc, 0.0);
}

// Deterministic coarse horizon and alcove sky visibility from `level_columns` for a far hit at
// `p` with unit shading normal `n`, pure geometric face normal `nf` and clip level `level`
// (Plan 0153 Phases 2 and 4b): lifts along `nf` out of the hit's own column cell, checks overhead
// canopy/overhang cover on horizontal faces only (so fluted vertical cliffs never self-trip
// `COVER_CAP`), and evaluates 8 azimuths over two non-overlapping mip rings (`mip 2` at
// `6 * map_cell` and `mip 4` at `26 * map_cell`), skipping backward/parallel azimuths on vertical
// walls so open cliffs never self-occlude while canyon floors/alcoves stay darkened.
fn far_sky_horizon(p: vec3<f32>, n: vec3<f32>, nf: vec3<f32>, level: u32) -> f32 {
    let open_frac = clamp(0.5 * (1.0 + n.z), 0.0, 1.0);
    if (open_frac <= 0.0 || far.levels == 0u || far.window <= 0
        || (params.lighting & LIGHTING_HOOK_SKY_END_IS_SKY) != 0u) {
        return open_frac;
    }
    let k0 = clamp(level, 1u, far.levels);
    let cell_vox = f32(1u << k0);
    let map_cell = f32(COLUMN_CELL << k0);
    let is_wall = abs(nf.z) < 0.5;
    let lift_xy = map_cell + 0.5 * cell_vox;
    let q = vec3<f32>(
        p.x + nf.x * lift_xy,
        p.y + nf.y * lift_xy,
        p.z + select(max(nf.z, 0.0) * cell_vox + 0.5 * cell_vox, 0.5 * cell_vox, is_wall),
    );
    var cover = 1.0;
    if (!is_wall) {
        let own_h = far_col_height(k0, vec2<i32>(floor(q.xy)), 0u);
        cover = select(1.0, clamp(1.0 - (own_h - q.z) / (2.0 * map_cell), COVER_CAP, 1.0), own_h > q.z);
    }
    let d0 = 6.0 * map_cell;
    let d1 = 26.0 * map_cell;
    let deff0 = 7.0 * map_cell;
    let deff1 = 30.0 * map_cell;
    var open_sum = 0.0;
    var vis_sum = 0.0;
    for (var k = 0u; k < 8u; k++) {
        let phi = f32(k) * (0.25 * PI);
        let u = vec2<f32>(cos(phi), sin(phi));
        if (is_wall && dot(u, nf.xy) <= 0.25) {
            continue;
        }
        let c = dot(u, n.xy);
        var t_min = 0.0;
        var t_max = 0.5 * PI;
        if (n.z >= 0.0) {
            if (c < 0.0) {
                t_min = atan2(-c, max(n.z, 1.0e-5));
            }
        } else {
            if (c <= 0.0) {
                continue;
            }
            t_max = atan2(c, -n.z);
        }
        let ok = far_sector_integral(c, n.z, t_min, t_max);
        if (ok <= 1.0e-5) {
            continue;
        }
        let h0 = far_col_height(k0, vec2<i32>(floor(q.xy + u * d0)), 2u);
        let h1 = far_col_height(k0, vec2<i32>(floor(q.xy + u * d1)), 4u);
        let tan_h = max(max((h0 - q.z) / deff0, (h1 - q.z) / deff1) - 0.04, 0.0);
        let th = atan(tan_h);
        open_sum += ok;
        vis_sum += far_sector_integral(c, n.z, max(t_min, th), t_max);
    }
    let ratio = select(1.0, vis_sum / open_sum, open_sum > 1.0e-5);
    return clamp(open_frac * cover * ratio, 0.0, 1.0);
}

// Whether voxel `v` lies in a held dig box (the boxes the frame keeps for a dig after its kill
// boxes, edits.wgsl, from the edit's frame until the live queue holds no dig and a fade's frames
// more) dilated by one voxel: the voxel test the CPU's
// held record splits a cell's faces by (`bake::held`), so the faces read here are its dig faces.
fn in_held_box(v: vec3<i32>) -> bool {
    for (var i = edits.count; i < edits.count + edits.held; i++) {
        if (all(v >= edits.boxes[2u * i].xyz - 1) && all(v <= edits.boxes[2u * i + 1u].xyz + 1)) {
            return true;
        }
    }
    return false;
}

// Face `face` of voxel `v`'s held dig value (ADR-0082) in x, with a 1 in
// y: where the voxel lies in a held dig box, its own cell's record holds no KEY_BAKED and the
// first key word's bit `face` (`bake::DIG_HELD`; SKY_STALE or not), the direction's sky byte,
// which no other read takes (the record's mask lacks the direction or it holds no VIS_BAKED,
// so `store_sky_cell` reads none). 0 in y for none. Read for the pixel's own cell alone, where
// `store_sky_visibility` finds no direction; no 2 x 2 tap reads it.
fn store_dig_held(head: StoreHead, v: vec3<i32>, face: u32) -> vec2<f32> {
    if (edits.held == 0u || !in_held_box(v)) {
        return vec2<f32>(0.0);
    }
    let at = store_cell_at(head, v >> vec3<u32>(head.shift));
    let rec = at.x;
    if (rec == 0u || (store[rec + KEY_WORD + 1u] & KEY_BAKED) != 0u
        || ((store[rec + KEY_WORD] >> face) & 1u) == 0u) {
        return vec2<f32>(0.0);
    }
    return vec2<f32>(store_byte(store_fade(at.y), rec, VIS_WORD, face), 1.0);
}

// Whether a stale ring face's pair holds its record's estimate at the cap (`Params::history`
// bit 5, set on every frame with a history): at a pixel with no light history (`hist`). Its
// term is then the record's baked term (temporal.wgsl's stale-ring path), the one it showed
// before the dig marked the record stale, until the re-bake lands.
fn dig_ring_held(hist: bool) -> bool {
    return (params.history & 32u) != 0u && !hist;
}

// Whether hit `rec` of lighting pixel `gid` reads the light passes' history
// (`Lighting::light_history_far`): `Params::history` bit 0, where the far normal's weight is 1.
fn light_history_at(gid: vec2<u32>, rec: HitRecord) -> bool {
    if ((params.history & 1u) == 0u) {
        return false;
    }
    return far_normal_weight(params.views[view_of(gid)], rec.t) >= 1.0;
}

// The store's light at a far record over the ramp past level 1's start (`light_ramp_far`'s
// weight `wr` < 1), read as the near face beside it: `light` the store's value (the chain's
// where no record; by normal under LIGHTING_STORE_BY_NORMAL) and sky term (the record or its
// fallback) at `1 - wr`, before the exposure; `sky` whether the sky term answered; `key` the
// key record where LIGHTING_KEY_COLUMN is clear (`store_key_visibility`'s pair).
struct RampStore {
    light: vec3<f32>,
    sky: bool,
    key: vec2<f32>,
}

fn ramp_store_light(rec: HitRecord, nf: vec3<f32>, wr: f32, want_key: bool) -> RampStore {
    var out = RampStore();
    let head = store_head();
    let voxel = store_voxel(rec.p, nf);
    let face = store_face(rec.axis, nf);
    let has_sky = sky_on();
    let bs = store_brick_value_and_sky(head, voxel, face, has_sky);
    var value = bs.value;
    if (value.w == 0.0) {
        value = store_fallback(head, voxel, face);
    }
    if (value.w > 0.0) {
        var e = value;
        if ((params.lighting & LIGHTING_STORE_BY_NORMAL) != 0u && any(rec.n != nf)) {
            e = store_value_by_normal(head, voxel, face, value, rec.n);
        }
        out.light = e.xyz * (1.0 - wr);
    }
    if (has_sky) {
        var sv = bs.sky;
        if (sv.y == 0.0) {
            sv = store_sky_fallback(head, voxel, face, rec.p, nf, true);
        }
        if (sv.y > 0.0) {
            out.light += sky_baked_term(head, voxel, face, sv.x, rec, nf) * (1.0 - wr);
            out.sky = true;
        }
    }
    if (want_key && (params.lighting & LIGHTING_KEY_COLUMN) == 0u) {
        out.key = store_key_visibility(head, voxel, face, rec.n);
    }
    return out;
}

// The smoothed normal `g` of a cube-face hit whose stored shading normal `n` is the far normal's
// blend `normalize(mix(f, g, w))` toward it from face normal `f` (the hit's axis, signed as `n`
// leans): `w g = l n - (1 - w) f` with `l = |mix|` the root of
// `l^2 - 2 l (1 - w) (n.f) + (1 - w)^2 - w^2 = 0`, real for `w >= 1/2`; `n` itself at 1.
fn far_unmixed(rec: HitRecord, w: f32) -> vec3<f32> {
    if (w >= 1.0 || rec.axis < 0) {
        return rec.n;
    }
    let f = select(vec3<f32>(0.0), vec3<f32>(select(-1.0, 1.0, rec.n[rec.axis] >= 0.0)), axis_mask(rec.axis));
    let k = 1.0 - w;
    let nf = dot(rec.n, f);
    let l = k * nf + sqrt(max(k * k * nf * nf - k * k + w * w, 0.0));
    return normalize(l * rec.n - k * f);
}

// Whether view `a` is view `b` but for the jitter: the same origin, axes and frustum.
fn view_still(a: View, b: View) -> bool {
    return all(a.origin == b.origin) && all(a.right == b.right) && all(a.up == b.up)
        && all(a.fwd == b.fwd) && a.tan_left == b.tan_left && a.tan_right == b.tan_right
        && a.tan_up == b.tan_up && a.tan_down == b.tan_down;
}

// Whether previous hit `prev` agrees with this frame's hit `rec` (reprojected to `pp`) within
// `tol` voxels: a hit of the same thing, with the same material and a normal within
// HISTORY_COS, or with LIGHTING_HOOK_ANY_HISTORY whatever the material and normal. Where
// `stair_w` is over one half (the stair test) the smoothed normals (`far_unmixed`, both at this
// hit's weight) are compared within HISTORY_COS and the material is not: a tread and its
// riser under the jitter share the irradiance history, which is before albedo. With `own_still`
// (a world hit's own pixel at a still camera, `view_still`) only the thing is tested, not the
// position, the material or the normal: the pixel's footprint is the same as the frame
// before's, and under the jitter its hit moves between the faces inside it (a trunk's side and
// its top, two faces of a corner), whose irradiance the footprint's history averages.
fn history_agrees(prev: HitRecord, rec: HitRecord, pp: vec3<f32>, tol: f32, own_still: bool) -> bool {
    if (!prev.found || !same_thing(prev, rec)) {
        return false;
    }
    if (own_still) {
        return true;
    }
    if (distance(prev.p, pp) > tol) {
        return false;
    }
    if ((params.lighting & LIGHTING_HOOK_ANY_HISTORY) != 0u) {
        return true;
    }
    if (stair_w > 0.5) {
        return dot(far_unmixed(prev, stair_w), far_unmixed(rec, stair_w)) >= HISTORY_COS;
    }
    return prev.material == rec.material && dot(prev.n, rec.n) >= HISTORY_COS;
}

// Counts a reset pixel's cause into `counters` (COUNT_STORE only): the first test previous
// hit `prev` fails, in the order material (word 6; not under the stair test), normal (word 7;
// the smoothed normals under it), anything else (word 8; every cause where `own_still`, which
// tests neither material nor normal).
fn count_rejection(prev: HitRecord, rec: HitRecord, own_still: bool) {
    if (own_still) {
        atomicAdd(&counters[8], 1u);
        return;
    }
    let stair = stair_w > 0.5;
    var cos = dot(prev.n, rec.n);
    if (stair) {
        cos = dot(far_unmixed(prev, stair_w), far_unmixed(rec, stair_w));
    }
    if (prev.found && same_thing(prev, rec) && !stair && prev.material != rec.material) {
        atomicAdd(&counters[6], 1u);
    } else if (prev.found && same_thing(prev, rec) && cos < HISTORY_COS) {
        atomicAdd(&counters[7], 1u);
    } else {
        atomicAdd(&counters[8], 1u);
    }
}
