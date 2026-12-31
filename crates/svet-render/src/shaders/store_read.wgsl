// The light store's reads of the temporal pass (`bake::Store`, ADR-0053): a record's value
// by cell and face, the sky and key visibilities, the block summaries and the missing-light
// chain. Compiled before `temporal.wgsl`, which declares what this module reads.
//
// Bindings (temporal.wgsl's group 2):
//   10  storage, read        store      the store's words
//   15  storage, read        sky_e      the sky's irradiance by direction

// The store's words and a record's layout: hitrec.wgsl's STORE_ORIGIN to TABLE_COARSE.

// The value of an rgb9e5 word: three 9-bit mantissas over a shared exponent, biased by 15 + 9.
// `e in 0..=31` maps exact IEEE-754 exponent `e - 24 + 127 = e + 103` without `ldexp`.
fn rgb9e5_decode(w: u32) -> vec3<f32> {
    let m = vec3<u32>(w & 511u, (w >> 9u) & 511u, (w >> 18u) & 511u);
    return vec3<f32>(m) * bitcast<f32>(((w >> 27u) + 103u) << 23u);
}

// The store's window in chunks and its brick level's cell as a shift, read once a pixel.
struct StoreHead {
    origin: vec3<i32>,
    size: vec3<i32>,
    // 2 (4 voxels, flags bit 1) or 3 (the brick).
    shift: u32,
};

fn store_head() -> StoreHead {
    return StoreHead(params.store_origin.xyz, params.store_size.xyz, u32(params.store_origin.w));
}

// Per-pixel 1-entry cache of `store_table` (`store` and `head` are immutable across a pixel):
// avoids repeating the chunk-table load across 2 x 2 taps, normal-mixed directions, and summaries.
var<private> store_tbl_valid: bool = false;
var<private> store_tbl_chunk: vec3<i32> = vec3<i32>(0);
var<private> store_tbl_word: u32 = 0u;

// Chunk `c`'s table word (world chunks): its block's first word with the TABLE_COARSE flag, 0 for
// none or outside the window.
fn store_table(head: StoreHead, c: vec3<i32>) -> u32 {
    if (store_tbl_valid && all(c == store_tbl_chunk)) {
        return store_tbl_word;
    }
    let w = c - head.origin;
    var word = 0u;
    if (!any(w < vec3<i32>(0)) && !any(w >= head.size)) {
        if (COUNT_STORE) {
            atomicAdd(&counters[9], 1u);
        }
        word = store[STORE_TABLE + u32(w.x + head.size.x * (w.y + head.size.y * w.z))];
    }
    store_tbl_valid = true;
    store_tbl_chunk = c;
    store_tbl_word = word;
    return word;
}

// A block's landing fade (ADR-0108): while it runs, a value read of one of the block's records
// is the mix of what the block fades from and its own. It fades from the same record of the
// block it replaced, or (a first block) from the missing-light chain's record in its head. The
// replaced block may have been fading itself when this one landed: its value is then its own
// fade's, stopped at this block's stamp (a second link, the last).
struct StoreFade {
    // The weight of the block's own words (`store_fade_weight`); 1 with no fade running.
    t: f32,
    // The first link, from the block: where its from record lies and whether the sky
    // visibilities ride it.
    link: StoreLink,
    // The weight of the from block's own words in its value (`store_link_weight`); 1 with no
    // second link.
    t2: f32,
    // The second link, from the from block.
    link2: StoreLink,
};

// What a fading block's records fade from.
struct StoreLink {
    // The from block's first word less the block's, wrapping: a record's word there is its own
    // plus this. Unused under `chain`.
    delta: u32,
    // The first word of the chain's record the block fades from; 0: from a block.
    chain: u32,
    // The sky visibilities ride the fade.
    vis: bool,
};

// The link of the block at word `block` with shape `shape` to what it fades from.
fn store_link(block: u32, shape: u32) -> StoreLink {
    let old = store[block + STORE_FADE_FROM];
    let chain = select(0u, block + STORE_FADE_CHAIN, old == 0u);
    return StoreLink(old - block, chain, (shape & STORE_FADE_VIS) != 0u);
}

// The fade of the block whose table word, TABLE_COARSE off, is `word`; none without
// TABLE_FADING or when `STORE_FADING` is specialized false (Plan 0110 Phase 1).
fn store_fade(word: u32) -> StoreFade {
    let none = StoreLink(0u, 0u, false);
    if (!STORE_FADING || (word & TABLE_FADING) == 0u) {
        return StoreFade(1.0, none, 1.0, none);
    }
    let block = word & TABLE_FIRST;
    let at = store[block + STORE_FADE_AT];
    if (at == 0u) {
        return StoreFade(1.0, none, 1.0, none);
    }
    let shape = store[block + STORE_FADE_SHAPE];
    let t = store_fade_weight(at, shape);
    if (t >= 1.0) {
        return StoreFade(1.0, none, 1.0, none);
    }
    let link = store_link(block, shape);
    if (link.chain != 0u) {
        return StoreFade(t, link, 1.0, none);
    }
    let old = block + link.delta;
    let shape2 = store[old + STORE_FADE_SHAPE];
    let t2 = store_link_weight(store[old + STORE_FADE_AT], shape2, at);
    if (t2 >= 1.0) {
        return StoreFade(t, link, 1.0, none);
    }
    return StoreFade(t, link, t2, store_link(old, shape2));
}

// The value the rgb9e5 word `face` of the record at `rec` fades from over `link`: the from
// block's word, or the chain's record's where its mask holds the direction (0 where not:
// `bake::fallback_block`).
fn store_link_rgb(link: StoreLink, rec: u32, face: u32) -> vec3<f32> {
    if (link.chain == 0u) {
        return rgb9e5_decode(store[rec + link.delta + face]);
    }
    if (((store[link.chain + 6u] >> (16u + face)) & 1u) == 0u) {
        return vec3<f32>(0.0);
    }
    return rgb9e5_decode(store[link.chain + face]);
}

// The value of the rgb9e5 word `face` (a direction) of the record at `rec` through its
// block's fade; the word itself outside a fade.
fn store_rgb(fade: StoreFade, rec: u32, face: u32) -> vec3<f32> {
    let to = rgb9e5_decode(store[rec + face]);
    if (!STORE_FADING || fade.t >= 1.0) {
        return to;
    }
    var was = store_link_rgb(fade.link, rec, face);
    if (fade.t2 < 1.0) {
        was = mix(store_link_rgb(fade.link2, rec + fade.link.delta, face), was, fade.t2);
    }
    return mix(was, to, fade.t);
}

// The sky visibility byte, in [0, 1] in x, that direction `face` of the record at `rec` fades
// from over `link`, with a 1 in y where it mixes, under `bake::fade_mix`'s tests: where the fade
// carries visibilities (`link.vis`) and both records hold VIS_BAKED and neither SKY_STALE.
fn store_link_byte(link: StoreLink, rec: u32, face: u32) -> vec2<f32> {
    let at = VIS_WORD + face / 4u;
    let shift = 8u * (face % 4u);
    var old = rec + link.delta;
    if (link.chain != 0u) {
        old = link.chain;
    }
    let a = store[old + VIS_WORD + 1u];
    let b = store[rec + VIS_WORD + 1u];
    if (!link.vis || (a & b & VIS_BAKED) == 0u || ((a | b) & SKY_STALE) != 0u) {
        return vec2<f32>(0.0);
    }
    return vec2<f32>(f32((store[old + at] >> shift) & 255u) / 255.0, 1.0);
}

// Direction `face`'s sky visibility byte, in [0, 1], of the record at `rec` through its block's
// fade (`store_link_byte`); outside a fade, and where the bytes do not mix, the record's own
// byte. Sky bytes (`VIS_WORD`) are stored perceptually (`sqrt(v)`, Plan 0155 Phase 4b) so dark
// interiors keep 255x finer resolution and decode back to linear via `v * v`.
fn store_byte(fade: StoreFade, rec: u32, face: u32) -> f32 {
    var out = f32((store[rec + VIS_WORD + face / 4u] >> (8u * (face % 4u))) & 255u) / 255.0;
    if (STORE_FADING && fade.t < 1.0) {
        let was = store_link_byte(fade.link, rec, face);
        if (was.y > 0.0) {
            var x = was.x;
            if (fade.t2 < 1.0) {
                let was2 = store_link_byte(fade.link2, rec + fade.link.delta, face);
                if (was2.y > 0.0) {
                    x = mix(was2.x, x, fade.t2);
                }
            }
            out = mix(x, out, fade.t);
        }
    }
    return out * out;
}

// Direction `face`'s packed 10-bit `R3G4B3` chromatic sky tint of record `rec` (ADR-0131):
// neutral `vec3(1.0)` on unglazed records (`SKY_TINT_BAKED == 0`, one bit-test).
fn decode_tint_face(rec: u32, face: u32) -> vec3<f32> {
    let hi = store[rec + TINT_WORD + 1u];
    if ((hi & SKY_TINT_BAKED) == 0u) {
        return vec3<f32>(1.0);
    }
    let w = select(store[rec + TINT_WORD], hi, face >= 3u);
    let shift = 10u * (face % 3u);
    let p = (w >> shift) & 0x3FFu;
    return vec3<f32>(
        f32(p & 7u) / 7.0,
        f32((p >> 3u) & 15u) / 15.0,
        f32((p >> 7u) & 7u) / 7.0,
    );
}

// The chromatic sky tint in xyz that direction `face` of record `rec` fades from over `link`,
// with 1 in w where sky visibilities mix (`store_link_byte`'s gate; ADR-0108, ADR-0131).
fn store_link_tint(link: StoreLink, rec: u32, face: u32) -> vec4<f32> {
    var old = rec + link.delta;
    if (link.chain != 0u) {
        old = link.chain;
    }
    let a = store[old + VIS_WORD + 1u];
    let b = store[rec + VIS_WORD + 1u];
    if (!link.vis || (a & b & VIS_BAKED) == 0u || ((a | b) & SKY_STALE) != 0u) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(decode_tint_face(old, face), 1.0);
}

// Direction `face`'s chromatic sky tint of record `rec` through its block's ADR-0108 fade.
fn store_sky_tint(fade: StoreFade, rec: u32, face: u32) -> vec3<f32> {
    var out = decode_tint_face(rec, face);
    if (STORE_FADING && fade.t < 1.0) {
        let was = store_link_tint(fade.link, rec, face);
        if (was.w > 0.0) {
            var x = was.xyz;
            if (fade.t2 < 1.0) {
                let was2 = store_link_tint(fade.link2, rec + fade.link.delta, face);
                if (was2.w > 0.0) {
                    x = select(mix(was2.xyz, x, fade.t2), x, all(was2.xyz == x));
                }
            }
            out = select(mix(x, out, fade.t), out, all(x == out));
        }
    }
    return out;
}

// Cell `c`'s (world cells of 1 << `head.shift` voxels) record's first word in x, 0 where its
// brick has no record, and its block's first word with its TABLE_FADING flag in y (what
// `store_fade` takes). A brick's record is its cells'
// BRICK_WORDS records, `x + n (y + n z)` with n cells a side, just before its run.
fn store_cell_at(head: StoreHead, c: vec3<i32>) -> vec2<u32> {
    let per = 3u - head.shift;
    let b = c >> vec3<u32>(per);
    let word = store_table(head, b >> vec3<u32>(3u));
    let block = word & TABLE_FIRST;
    if (block == 0u) {
        return vec2<u32>(0u);
    }
    let fades = word & ~TABLE_COARSE;
    let s = b & vec3<i32>(7);
    if (COUNT_STORE) {
        atomicAdd(&counters[9], 1u);
    }
    let dir = store[block + u32(s.x + 8 * (s.y + 8 * s.z))];
    if (dir == 0u) {
        return vec2<u32>(0u, fades);
    }
    let n = 1 << per;
    let l = c & vec3<i32>(n - 1);
    let sub = u32(l.x + n * (l.y + n * l.z));
    let cells = u32(n * n * n);
    return vec2<u32>(block + (dir >> 11u) - BRICK_WORDS * cells + BRICK_WORDS * sub, fades);
}

// Cell `c`'s value for direction `face` times its material's emission scale now in rgb, with a
// 1 in a; 0 where its brick has no record or the cell no face of that direction.
fn store_cell(head: StoreHead, c: vec3<i32>, face: u32) -> vec4<f32> {
    let at = store_cell_at(head, c);
    let rec = at.x;
    if (rec == 0u) {
        return vec4<f32>(0.0);
    }
    let tail = store[rec + 6u];
    if (((tail >> (16u + face)) & 1u) == 0u) {
        return vec4<f32>(0.0);
    }
    let x = store_rgb(store_fade(at.y), rec, face);
    return vec4<f32>(x * emission_scale[tail & 0xFFFFu], 1.0);
}

// Cell `c`'s chromatic sky visibility (`vis * tint`) for direction `face` (ADR-0070, ADR-0131)
// in xyz, with a 1 in w; 0 where its record lacks the direction or was baked with no sky.
fn store_sky_cell_rgb(head: StoreHead, c: vec3<i32>, face: u32) -> vec4<f32> {
    let at = store_cell_at(head, c);
    let rec = at.x;
    if (rec == 0u || ((store[rec + 6u] >> (16u + face)) & 1u) == 0u
        || (store[rec + VIS_WORD + 1u] & VIS_BAKED) == 0u) {
        return vec4<f32>(0.0);
    }
    let fade = store_fade(at.y);
    let v = store_byte(fade, rec, face);
    return vec4<f32>(v * store_sky_tint(fade, rec, face), 1.0);
}

// Hoisted 2 x 2 in-plane cell basis (`store_tap`, hitrec.wgsl) computed once per 4-tap lookup
// (Plan 0110 Phase 1).
struct StoreTapGrid {
    own: vec3<i32>,
    lo: vec3<i32>,
    ma: vec3<bool>,
    mb: vec3<bool>,
    fa: f32,
    fb: f32,
};

fn store_tap_grid(v: vec3<i32>, face: u32, shift: u32) -> StoreTapGrid {
    let size = f32(1u << shift);
    let axis = face / 2u;
    let ta = (axis + 1u) % 3u;
    let tb = (axis + 2u) % 3u;
    let own = v >> vec3<u32>(shift);
    let g = (vec3<f32>(v) + 0.5) / size - 0.5;
    let lo = vec3<i32>(floor(g));
    let f = g - floor(g);
    let axes = vec3<u32>(0u, 1u, 2u);
    return StoreTapGrid(own, lo, axes == vec3<u32>(ta), axes == vec3<u32>(tb), f[ta], f[tb]);
}

fn store_tap_at(grid: StoreTapGrid, i: i32) -> StoreTap {
    let oa = i & 1;
    let ob = i >> 1u;
    let cell = select(select(grid.own, grid.lo + vec3<i32>(oa), grid.ma), grid.lo + vec3<i32>(ob), grid.mb);
    let wa = select(1.0 - grid.fa, grid.fa, oa == 1);
    let wb = select(1.0 - grid.fb, grid.fb, ob == 1);
    return StoreTap(cell, wa * wb);
}

// Face `face` of voxel `v`'s chromatic sky visibility (`vis * tint` in xyz, 1 in w): the 2 x 2
// cells' (`store_tap`) bilinear over those that hold it; the voxel's own cell's where none does
// with weight. 0 in w where its own cell holds none.
fn store_sky_visibility_rgb(head: StoreHead, v: vec3<i32>, face: u32) -> vec4<f32> {
    let s = head.shift;
    let own_cell = vec3<i32>(v.x >> s, v.y >> s, v.z >> s);
    let own = store_sky_cell_rgb(head, own_cell, face);
    if (own.w == 0.0) {
        return own;
    }
    let grid = store_tap_grid(v, face, s);
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    for (var i = 0; i < 4; i++) {
        let tap = store_tap_at(grid, i);
        var r = own;
        if (!all(tap.cell == own_cell)) {
            r = store_sky_cell_rgb(head, tap.cell, face);
        }
        sum += r.xyz * (tap.w * r.w);
        weight += tap.w * r.w;
    }
    if (weight > 0.0) {
        return vec4<f32>(sum / weight, 1.0);
    }
    return own;
}

// Chunk `c`'s summary's sky visibility for `face` in x, with a 1 in y; 0 where the chunk holds
// no block, or its summary lacks the direction or was baked with no sky.
fn store_summary_sky(head: StoreHead, c: vec3<i32>, face: u32) -> vec2<f32> {
    let word = store_table(head, c) & ~TABLE_COARSE;
    let block = word & TABLE_FIRST;
    if (block == 0u) {
        return vec2<f32>(0.0);
    }
    return record_sky(word, block + STORE_SUMMARY_AT, face);
}

// The no-record prior's sky visibility for face `face` of voxel `v` (hit `p`, lifted along `n`
// for the column), whose own cell holds none: the chunk's own summary's while no dig job is
// queued for the chunk (its summary not SKY_STALE); else, where the face holds the no-record value
// (`no_record_holds`: the face in the open or where no sky ray is drawn,
// `drawn` false, mirror.wgsl's `sky_ray_drawn`) that value (`no_record_value`) where the chunk's
// summary is not stale; 0 in y for none (the light pass casts the sky ray), and under the
// `black` and `parent` modes. Roofed enclosed interior faces (`!above_column`, Plan 0224 Phase 1)
// clamp fallback sky visibility to 0 while keeping y = 1 (`shade.wgsl::sky_chained` parity) so
// exterior roof summaries never band unbaked or summary-only interior gallery walls.
fn store_sky_fallback(head: StoreHead, v: vec3<i32>, face: u32, p: vec3<f32>, n: vec3<f32>, drawn: bool) -> vec2<f32> {
    let mode = store_mode();
    if (mode == 0u || mode == MISSING_PARENT) {
        return vec2<f32>(0.0);
    }
    let c = v >> vec3<u32>(6u);
    var out = store_summary_sky(head, c, face);
    if (out.y == 0.0 && no_record_holds(p, n, drawn) && !summary_stale(head, c)) {
        out = vec2<f32>(no_record_value(head, c, face, p, n).x, 1.0);
    }
    if (out.y > 0.0 && out.x > 0.0) {
        let q = p + n * (f32(COLUMN_CELL) + 0.5);
        if (!above_column(q)) {
            var enclosed = true;
            let n_probes = select(1, 4, n.z >= 0.5);
            for (var k = 0; k < n_probes; k++) {
                var off = n * 16.0;
                if (n.z >= 0.5) {
                    if (k == 0) {
                        off = vec3<f32>(48.0, 0.0, 0.0);
                    } else if (k == 1) {
                        off = vec3<f32>(-48.0, 0.0, 0.0);
                    } else if (k == 2) {
                        off = vec3<f32>(0.0, 48.0, 0.0);
                    } else {
                        off = vec3<f32>(0.0, -48.0, 0.0);
                    }
                }
                if (above_column(q + off)) {
                    enclosed = false;
                    break;
                }
            }
            if (enclosed) {
                out.x = 0.0;
            }
        }
    }
    return out;
}

// `sky_open_irradiance_in` and `sky_open_by_normal_in` (sky.wgsl) over this pass's `sky_e`.
fn sky_open_irradiance(dir: u32) -> vec3<f32> {
    return sky_open_irradiance_in(sky_e, dir);
}

fn sky_open_by_normal(n: vec3<f32>) -> vec3<f32> {
    return sky_open_by_normal_in(sky_e, n);
}

// Lateral glazed `bake::Store` sky bounce (`SKY_TINT_BAKED != 0u`, ADR-0131, Plan 0224 Phase 2)
// coupled into downward-facing interior Gothic vaults (`n.z < 0`, where `light.wgsl::sky_ray`
// culls `d.z <= 0` to `0.0`). Accumulates stained-glass-transmitted faces (`raw_tint != 0x3FFu`)
// across a C0-continuous trilinear tent over nearby `64^3` chunk summaries (`STORE_SUMMARY_AT`),
// returning `ok = false` on all unglazed scenes (`SKY_TINT_BAKED == 0u`) so they stay bit-identical.
struct GlazedVaultSky {
    irrad: vec3<f32>,
    vis_rgb: vec3<f32>,
    ok: bool,
};

fn store_table_peek(head: StoreHead, c: vec3<i32>) -> u32 {
    let w = c - head.origin;
    if (any(w < vec3<i32>(0)) || any(w >= head.size)) {
        return 0u;
    }
    return store[STORE_TABLE + u32(w.x + head.size.x * (w.y + head.size.y * w.z))];
}

fn glazed_record_face(
    fade: StoreFade,
    rec: u32,
    tail: u32,
    t0: u32,
    t1: u32,
    f: u32,
    cw: f32,
) -> vec4<f32> {
    if (((tail >> (16u + f)) & 1u) == 0u) {
        return vec4<f32>(0.0);
    }
    let tw = select(t0, t1, f >= 3u);
    let shift = (f % 3u) * 10u;
    let raw = (tw >> shift) & 0x3FFu;
    if (raw == 0u || raw == 0x3FFu) {
        return vec4<f32>(0.0);
    }
    let sb = store_byte(fade, rec, f);
    if (sb <= 0.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(sb * store_sky_tint(fade, rec, f) * cw, cw);
}

fn store_glazed_vault_bounce(head: StoreHead, v: vec3<i32>) -> GlazedVaultSky {
    let pf = (vec3<f32>(v) + 0.5) * (1.0 / 64.0);
    let px = pf.x - 0.5;
    let py = pf.y - 2.5;
    let pz = pf.z - 2.5;
    let bx = i32(floor(px));
    let by = i32(floor(py));
    let bz = i32(floor(pz));
    let tx = px - f32(bx);
    let ty = py - f32(by);
    let tz = pz - f32(bz);

    var irrad_sum = vec3<f32>(0.0);
    var vis_sum = vec3<f32>(0.0);
    var w_sum = 0.0;
    for (var k = 0; k < 36; k++) {
        let ix = k % 2;
        let iy = (k / 2) % 6;
        let iz = k / 12;
        let wx = select(1.0 - tx, tx, ix == 1);
        var wy = 1.0;
        if (iy == 0) {
            wy = 1.0 - ty;
        } else if (iy == 5) {
            wy = ty;
        }
        var wz = 1.0;
        if (iz == 0) {
            wz = 1.0 - tz;
        } else if (iz == 2) {
            wz = tz;
        }
        let cw = wx * wy * wz;
        if (cw <= 1e-4) {
            continue;
        }
        let cc = vec3<i32>(bx + ix, by + iy, bz + iz);
        let word = store_table_peek(head, cc) & ~TABLE_COARSE;
        let block = word & TABLE_FIRST;
        if (block == 0u) {
            continue;
        }
        let rec = block + STORE_SUMMARY_AT;
        let t1 = store[rec + TINT_WORD + 1u];
        if ((store[rec + VIS_WORD + 1u] & VIS_BAKED) == 0u || (t1 & SKY_TINT_BAKED) == 0u) {
            continue;
        }
        let t0 = store[rec + TINT_WORD];
        let tail = store[rec + 6u];
        let fade = store_fade(word);
        let f0 = glazed_record_face(fade, rec, tail, t0, t1, 0u, cw);
        let f1 = glazed_record_face(fade, rec, tail, t0, t1, 1u, cw);
        let f2 = glazed_record_face(fade, rec, tail, t0, t1, 2u, cw);
        let f3 = glazed_record_face(fade, rec, tail, t0, t1, 3u, cw);
        let f5 = glazed_record_face(fade, rec, tail, t0, t1, 5u, cw);
        irrad_sum += f0.xyz * sky_open_irradiance(0u)
            + f1.xyz * sky_open_irradiance(1u)
            + f2.xyz * sky_open_irradiance(2u)
            + f3.xyz * sky_open_irradiance(3u)
            + f5.xyz * sky_open_irradiance(5u);
        vis_sum += f0.xyz + f1.xyz + f2.xyz + f3.xyz + f5.xyz;
        w_sum += f0.w + f1.w + f2.w + f3.w + f5.w;
    }
    if (w_sum > 0.0) {
        return GlazedVaultSky(irrad_sum / w_sum, vis_sum / w_sum, true);
    }
    return GlazedVaultSky(vec3<f32>(0.0), vec3<f32>(0.0), false);
}

// A cube face's baked sky term (ADR-0070, ADR-0131) at hit `rec` of voxel `v`, face `face`
// (face normal `nf`), whose visibility for its own direction is `vis` and chromatic sky tint is
// `tint` (`vec3(1.0)` on unglazed cells): about the 27-count gradient's normal `g` on a cube
// face (`rec.axis >= 0`), the mix over the directions `g` leans toward (`g_a^2` above 1e-4) of
// each direction's chromatic visibility times `sky_open_irradiance` of it, else `(vis * tint)`
// times the sky's irradiance above the horizon about the shading normal.
fn sky_baked_term(
    head: StoreHead,
    v: vec3<i32>,
    face: u32,
    vis: f32,
    tint: vec3<f32>,
    rec: HitRecord,
    nf: vec3<f32>,
) -> vec3<f32> {
    var n = rec.n;
    var term = (vis * tint) * sky_open_by_normal(n);
    if (rec.axis >= 0) {
        n = gradient27_normal(Hit(true, v, rec.axis, rec.t, rec.material), nf);
        var sum = vec3<f32>(0.0);
        var weight = 0.0;
        for (var a = 0u; a < 3u; a++) {
            let w = n[a] * n[a];
            if (w < 1e-4) {
                continue;
            }
            let dir = 2u * a + select(0u, 1u, n[a] > 0.0);
            var r = vec4<f32>(vis * tint, 1.0);
            if (dir != face) {
                r = store_sky_visibility_rgb(head, v, dir);
            }
            sum += r.xyz * sky_open_irradiance(dir) * (w * r.w);
            weight += w * r.w;
        }
        if (weight > 0.0) {
            term = sum / weight;
        }
    }
    // Downward-facing glazed Gothic vault skylight bounce (Plan 0224 Phase 2): because
    // `sky_ray` horizon-culls `d.z <= 0` and `sky_open_irradiance(4u) == 0`, couple lateral
    // glazed (`SKY_TINT_BAKED != 0u`) clerestory/rose skylight and sunlit floor/reveal stone
    // bounce into the `-z` (`n.z < 0`) lobe so `33 m` limestone vaults glow in daytime while
    // unglazed caves, overhangs and castles (`SKY_TINT_BAKED == 0u`) stay bit-identical.
    if (n.z < -0.02) {
        let gv = store_glazed_vault_bounce(head, v);
        if (gv.ok) {
            let down_w = n.z * n.z;
            // Upward light reaching `-z` ceiling vaults has bounced across the enclosed high
            // Lutetian-limestone and marble vessel (`albedo ~ [0.80, 0.75, 0.62]`), compensating
            // for `STORE_SUMMARY_AT` dilution across non-window bricks in the `64^3` chunk and
            // warming Rayleigh sky blue into luminous pale creamy blonde (Photos 03, 08).
            let stone_bounce = vec3<f32>(3.10, 2.76, 1.98);
            let irrad_mean = (gv.irrad.x + gv.irrad.y + gv.irrad.z) * (1.0 / 3.0);
            let warm_sky = mix(gv.irrad, vec3<f32>(irrad_mean), 0.45) * stone_bounce;
            term += down_w * warm_sky;
            if ((sky.flags & SKY_KEY) != 0u && sky.key_dir.z > 0.02) {
                let sun_elev = smoothstep(0.02, 0.18, sky.key_dir.z);
                let sun_i = sky.key_e * transmittance(sky_altitude(rec.p), sky.key_dir.z);
                let vis_mean = (gv.vis_rgb.x + gv.vis_rgb.y + gv.vis_rgb.z) * (1.0 / 3.0);
                let bounce_vis = mix(gv.vis_rgb, vec3<f32>(vis_mean), 0.55);
                term += down_w * bounce_vis * sun_elev * 0.24 * sun_i * stone_bounce;
            }
        }
    }
    // Warm sunlit reveal/floor bounce on sheltered interior walls (`vis < 0.35`) when the sun is
    // above the horizon (Plan 0155 Phase 4b, tinted by `tint` per ADR-0131): warms dawn/morning
    // unglazed interiors naturally while staying chromatic inside stained-glass rooms and
    // leaving open outdoor terrain (`vis >= 0.38`), dusk twilight, and cave lighting unchanged.
    if ((sky.flags & SKY_KEY) != 0u && sky.key_dir.z > 0.02 && vis > 0.0 && vis < 0.38) {
        let interior_w = 1.0 - smoothstep(0.16, 0.38, vis);
        let sun_elev = smoothstep(0.02, 0.18, sky.key_dir.z);
        let sun_i = sky.key_e * transmittance(sky_altitude(rec.p), sky.key_dir.z);
        let dir_w = 0.45 + 0.55 * max(dot(n, -sky.key_dir), 0.0);
        term += (vis * tint) * interior_w * sun_elev * (0.065 * dir_w) * sun_i;
    }
    return term;
}

// Combined result of the shared 2 x 2 brick-level lookup for emissive value, sky visibility and
// chromatic sky tint (ADR-0131).
struct StoreValueSky {
    value: vec4<f32>,
    sky: vec2<f32>,
    sky_tint: vec3<f32>,
};

// Shared 2 x 2 cell lookup for `store_brick_value`, `store_sky_visibility` and chromatic sky
// tint on face `face` of voxel `v`: resolves `store_cell_at`, the tail word and `store_fade`
// once per tap instead of twice (Plan 0149 Phase 2, ADR-0131).
fn store_brick_value_and_sky(head: StoreHead, v: vec3<i32>, face: u32, want_sky: bool) -> StoreValueSky {
    let grid = store_tap_grid(v, face, head.shift);
    let own_cell = grid.own;
    let face_bit = 1u << (16u + face);
    var val_sum = vec3<f32>(0.0);
    var val_w = 0.0;
    var sky_sum = 0.0;
    var sky_w = 0.0;
    var tint_sum = vec3<f32>(0.0);
    var any_tint = false;
    var own_sky_ok = false;
    for (var i = 0; i < 4; i++) {
        let tap = store_tap_at(grid, i);
        let at = store_cell_at(head, tap.cell);
        let rec = at.x;
        if (rec == 0u) {
            continue;
        }
        let tail = store[rec + 6u];
        if ((tail & face_bit) == 0u) {
            continue;
        }
        let fade = store_fade(at.y);
        let rgb = store_rgb(fade, rec, face) * emission_scale[tail & 0xFFFFu];
        val_sum += rgb * tap.w;
        val_w += tap.w;
        if (want_sky && (store[rec + VIS_WORD + 1u] & VIS_BAKED) != 0u) {
            let sb = store_byte(fade, rec, face);
            let st = store_sky_tint(fade, rec, face);
            if (any(st != vec3<f32>(1.0))) {
                any_tint = true;
            }
            sky_sum += sb * tap.w;
            tint_sum += (sb * st) * tap.w;
            sky_w += tap.w;
            if (all(tap.cell == own_cell)) {
                own_sky_ok = true;
            }
        }
    }
    let value = select(vec4<f32>(0.0), vec4<f32>(val_sum / val_w, 1.0), val_w > 0.0);
    let sky = select(vec2<f32>(0.0), vec2<f32>(sky_sum / sky_w, 1.0), own_sky_ok && sky_w > 0.0);
    let sky_tint = select(vec3<f32>(1.0), tint_sum / sky_sum, own_sky_ok && any_tint && sky_sum > 0.0);
    return StoreValueSky(value, sky, sky_tint);
}

// Face `face` of voxel `v` at the brick level: the direction values of the 2 x 2 cells around the
// voxel's centre in the face's plane (hitrec.wgsl's `store_tap`), bilinear over those that have
// the direction, or 0 in a where none does. hit.wgsl's `glass_store_value` is the same read over
// the hit pass's binding.
fn store_brick_value(head: StoreHead, v: vec3<i32>, face: u32) -> vec4<f32> {
    let grid = store_tap_grid(v, face, head.shift);
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    for (var i = 0; i < 4; i++) {
        let tap = store_tap_at(grid, i);
        let r = store_cell(head, tap.cell, face);
        sum += r.xyz * (tap.w * r.w);
        weight += tap.w * r.w;
    }
    if (weight > 0.0) {
        return vec4<f32>(sum / weight, 1.0);
    }
    return vec4<f32>(0.0);
}

// The flags word's missing-light mode, bits 2 and 3 (`bake::MissingLight::bits`): 0 black.
const MISSING_NEIGHBOR: u32 = 1u;
const MISSING_PARENT: u32 = 2u;

fn store_mode() -> u32 {
    return (store[STORE_FLAGS] >> 2u) & 3u;
}

// The record at word `rec`'s value for direction `face` times its material's emission scale now
// in rgb, with a 1 in a; 0 where its mask lacks the direction. `block` is the table word,
// TABLE_COARSE off, of the record's block, whose fade the value reads through (a summary), or
// 0 (a parent record).
fn store_record(block: u32, rec: u32, face: u32) -> vec4<f32> {
    let tail = store[rec + 6u];
    if (((tail >> (16u + face)) & 1u) == 0u) {
        return vec4<f32>(0.0);
    }
    let x = store_rgb(store_fade(block), rec, face);
    return vec4<f32>(x * emission_scale[tail & 0xFFFFu], 1.0);
}

// Chunk `c`'s summary's value for `face`; 0 where the chunk holds no block.
fn store_summary(head: StoreHead, c: vec3<i32>, face: u32) -> vec4<f32> {
    let word = store_table(head, c) & ~TABLE_COARSE;
    let block = word & TABLE_FIRST;
    if (block == 0u) {
        return vec4<f32>(0.0);
    }
    return store_record(word, block + STORE_SUMMARY_AT, face);
}

// The level-`level` (1 or 2) parent record over chunk `c` for `face` (`parent_record_at`); 0
// outside the table.
fn store_parent(head: StoreHead, c: vec3<i32>, level: u32, face: u32) -> vec4<f32> {
    let rec = parent_record_at(head, c, level);
    if (rec == 0u) {
        return vec4<f32>(0.0);
    }
    return store_record(0u, rec, face);
}

// The missing-light chain (ADR-0053) for face `face` of voxel `v`, which has no brick value:
// the first source holding the direction, nearest first, under the flags word's mode: the
// chunk's own summary; the mean of its six face neighbours' summaries that hold it (not under
// `parent`); the level-1 then level-2 parent record (not under `neighbor`). 0 in a for none,
// and at once under `black`. One value a chunk and direction, never per voxel.
fn store_fallback(head: StoreHead, v: vec3<i32>, face: u32) -> vec4<f32> {
    let mode = store_mode();
    if (mode == 0u) {
        return vec4<f32>(0.0);
    }
    let c = v >> vec3<u32>(6u);
    let own = store_summary(head, c, face);
    if (own.w > 0.0) {
        return own;
    }
    if (mode != MISSING_PARENT) {
        var sum = vec3<f32>(0.0);
        var n = 0.0;
        for (var f = 0u; f < 6u; f++) {
            // Face f's axis f / 2, toward -1 for an even face; built per component, since a
            // store through a runtime vector index is not portable.
            let sign = select(1, -1, (f & 1u) == 0u);
            let axis = f / 2u;
            let o = vec3<i32>(
                select(0, sign, axis == 0u),
                select(0, sign, axis == 1u),
                select(0, sign, axis == 2u),
            );
            let r = store_summary(head, c + o, face);
            sum += r.xyz * r.w;
            n += r.w;
        }
        if (n > 0.0) {
            return vec4<f32>(sum / n, 1.0);
        }
    }
    if (mode != MISSING_NEIGHBOR) {
        let p1 = store_parent(head, c, 1u, face);
        if (p1.w > 0.0) {
            return p1;
        }
        return store_parent(head, c, 2u, face);
    }
    return vec4<f32>(0.0);
}

// The stored part by shading normal `n` (ADR-0049) at voxel `v` whose hit face `face` read
// `c`: the cell's direction values for the directions `n` leans toward, `2a + (n_a > 0)` on
// each axis `a` with `n_a^2` above 1e-4, mixed by `n_a^2` over those that hold a value and
// renormalised; `c` where none does. The hit face's term is `c` itself.
fn store_value_by_normal(head: StoreHead, v: vec3<i32>, face: u32, c: vec4<f32>, n: vec3<f32>) -> vec4<f32> {
    var sum = vec3<f32>(0.0);
    var weight = 0.0;
    for (var a = 0u; a < 3u; a++) {
        let w = n[a] * n[a];
        if (w < 1e-4) {
            continue;
        }
        let dir = 2u * a + select(0u, 1u, n[a] > 0.0);
        var r = c;
        if (dir != face) {
            r = store_brick_value(head, v, dir);
        }
        sum += r.xyz * (w * r.w);
        weight += w * r.w;
    }
    if (weight > 0.0) {
        return vec4<f32>(sum / weight, 1.0);
    }
    return c;
}
