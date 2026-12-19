// The temporal pass: accumulates each pixel's irradiance and its moments over frames by
// reprojecting the hit through the previous frame's views (the world does not move; only the
// views, the edits and the entities do), and kills history where the world was edited.
// Compiled after common.wgsl, mirror.wgsl and hitrec.wgsl (without walk.wgsl or entity.wgsl),
// whose group-0 bindings, stateless mirror queries, hit-record helpers and entity reprojection
// helpers it uses.
//
// Bindings, group 2:
//   0  texture_2d<f32>   hit_pos_in      this frame's hit positions
//   1  texture_2d<u32>   hit_info_in     this frame's hit records
//   2  texture_2d<f32>   prev_pos_in     last frame's hit positions
//   3  texture_2d<u32>   prev_info_in    last frame's hit records
//   4  texture_2d<f32>   irradiance_in   this frame's irradiance from the light pass (a: 1
//                                        at a fresh pixel)
//   5  texture_2d<f32>   prev_accum_in   last frame's accumulated irradiance
//   6  texture_2d<f32>   prev_moments_in last frame's moments: luminance, its square, age
//   7  storage texture   accum_out       rgba16float: the accumulated irradiance, the
//                                        emissive part in rgb; in a 1 at a fresh pixel, else 0
//                                        (the upscalers' `fresh_lands`)
//   8  storage texture   moments_out     rgba16float: first and second moments of the
//                                        filtered irradiance's luminance (the direct part and a
//                                        fallback hit's emissive part), then the age: frames of
//                                        history reused, 0 after a reset; then 1 where the
//                                        emissive part is the store's (the a-trous passes it
//                                        through), 2 where the pair's sky term rides with it,
//                                        else 0; plus KIND_PASSES where no ray was cast
//                                        (`passes_filter`); with COUNT_STORE plus the sky
//                                        term's source word over 32 (`sky_source`)
//   9  uniform           edits           the frame's edit boxes (edits.wgsl's `Edits`)
//  10  texture_2d<f32>   strata_in       the gradient pass's strata (gradient.wgsl), read in
//                                        the gradient mode (Params.lighting bit 3): the
//                                        direct part's blend weight rises to twice the lambda averaged
//                                        over the 3 x 3 strata around the reprojected pixel's
//                                        (clamped to 1), and the age falls by that fraction
//  11  storage, read      store           the store (ADR-0046, `bake::Store`)
//  12  storage           counters        nine words, written only where the pipeline's
//                                        COUNT_STORE is true: word 0 counts this frame's
//                                        cube-face hits with no brick record value
//                                        (`store_missing`), word 1 those that read one, word 2
//                                        those whose voxel's chunk holds a coarse block
//                                        (TABLE_COARSE); of word 0's, word 3 those the
//                                        missing-light chain gave a value, word 4 those it left
//                                        black (every one of them under `black`); word 5 the
//                                        hits the history test ran on, and of those whose
//                                        history reset, the nearest previous pixel's first
//                                        failing test: word 6 the material, word 7 the
//                                        normal, word 8 any other (`count_rejection`)
//  13  texture_2d<f32>   direct_in       this frame's direct part from the light pass
//  14  texture_2d<f32>   prev_direct_in  last frame's accumulated direct part
//  15  storage texture   direct_out      rgba16float: the accumulated direct part, the list's
//                                        rgb and its luminance in a
//  16  storage, read      sky_e           `E_sky`, the sky's cosine-weighted irradiance about
//                                        each axis in face order (`sky_irradiance.wgsl`), xyz
//  17  texture_2d<f32>   vis_in          this frame's visibility samples from the light pass
//                                        (shade.wgsl's `vis_out`: the sky rays' share in r, 1 in
//                                        a where they were cast; the key light's visibility in
//                                        g, 1 in b where it falls on the face)
//  18  texture_2d<f32>   prev_pair_in    last frame's visibility pair
//  19  storage texture   pair_out        rgba16float: the visibility pair (ADR-0070): the sky
//                                        visibility's running mean in r, the key light's in g
//                                        (0 where it falls on no face), the sky's short mean in
//                                        b, the pair's age in a (the samples its mean holds, 0
//                                        where it holds none); where no ray was cast, the cap
//                                        plus the no-ray fade's frames left in a (`no_ray_fade`)
//
// The sky's term (ADR-0070) is a visibility times the sky's irradiance above the horizon about
// the shading normal now (`sky_open_by_normal`). Where the light pass cast no sky ray (a cube
// face whose own cell holds a fresh baked visibility, shade.wgsl's `sky_baked`), the
// visibility is the brick record's for the face's direction, read bilinear as the emissive
// value , with no screen history, and the pair is seeded with it (`seed`).
// Where the rays were cast, it is the visibility pair's running mean (`pair_step`): reprojected
// with the direct part's taps and reset where the direct part resets and on the sky-change
// bit, a reset pair seeded at age SEED_AGE from the best world-space estimate (the face's
// record visibility, a stale one included, else the column map's answer at the hit lifted into
// the face's air, `column_estimate`) and this frame's sample left out, a sample clamped at FIREFLY_K times the larger of the long and short means once the
// age passes SKY_SHORT, and the age falling toward SKY_FALL_MIN where the short mean leaves
// the long mean's band. At a cube face whose own cell holds a record (a stale ring brick's,
// the ray cast at it until its re-bake lands) the pair's mean is coloured by the baked term's
// form (`sky_baked_term`: the smoothed normal's mix and the bounce floor) with the pair's mean
// as the face's own visibility, so the switch at the stale bit is between two estimates of one
// term (ADR-0070), and where the pair is at its cap it rides with the stored part around the
// filter as the baked term does (the moments' w 2; atrous.wgsl adds no pair term there);
// elsewhere the term is `sky_pair_term`, which the a-trous and composite passes add from the
// pair. The ray's term joins no screen history: its luminance joins the
// moments, and the filter's input (atrous.wgsl `variance`) or, with the filter off, the
// composite adds it from this frame's pair (`sky_pair_term`, sky.wgsl).
// The key light's term is `key_light_at(p, n)` times its visibility's running mean in the
// pair's g (`key_mean`): over the direct part's history age capped at `key_history`, reset
// where the direct part's history resets (no accepted taps, an edit box, a fresh pixel) and on
// the sky-change bit, but not on a change of the list of lights; no clamp (the term is
// bounded); at a far record (level over 0) the store's lit value (ADR-0112, `lit_read`: the
// visibility times the cosine), no ray and no history, in its slot tagged as the horizon's.
// It joins the direct part at the direct part's blend weight. A traced source's value (the cast
// ray's sample and the near cover, from the light pass; the record here) is times the clip
// levels' horizon past the window (`key_levels_visibility`); the horizon, its near map cell's
// store, holds the levels already. Over the handoff's band (`term_handoff`) a window hit's
// visibility times its cosine mixes toward level 1's lit value. A cube
// face's far estimate (ADR-0079) is the store's fresh baked key
// visibility (`store_key_visibility`: bilinear over the 2 x 2 cells, mixed over the shading
// normal's directions as the smoothed sky term; never under LIGHTING_KEY_COLUMN), else the
// column map's horizon toward the sun (`key_horizon_at`). Where the light pass cast no
// key ray (the sample's b KEY_FROM_STORE: the far normal's weight `w` at 1, or at least one
// half under LIGHTING_KEY_STEP) the visibility is that estimate with no screen history, a
// switch of its source riding one fade (`key_far_fade`, the pair's g tagged by the source);
// elsewhere the mean, seeded from the estimate at a reset, blended toward it by `w`
// (LIGHTING_KEY_STEP: none below one half). Under `key_approach_at` a cast sample
// is the closest-approach visibility of the disc's centre ray, a function of the hit alone,
// taken as it is with no mean and nothing for a reset to restart; the pair's g holds it where
// `w` is 0, and inside the band the far estimate with its landing's fade.
//
// A cube face's emissive part (`reads_store`) is its brick record's value for its direction
// (`store_brick_value`; with Params.lighting bit 14, where the shading normal is not the face
// normal, the mix by the normal of `store_value_by_normal`), times the dominant material's
// emission scale now and this frame's exposure, with no screen history, the same value at every
// pixel of the face. With no value, the flags word's missing-light mode (ADR-0053,
// `store_fallback`) reads a chain of summaries, nearest first: the chunk's own block's, the
// mean of its six face neighbours', the level-1 then level-2 parent record; 0 where none holds
// the direction, and 0 at once under `black`.
// An entity hit under LIGHTING_ENTITY_WORLD (`entity_reads_store`) reads the store the same
// way, as if it were a face of the shading normal's dominant axis `a`, pointing the normal's
// way: the voxel half a voxel behind the hit along that axis (in the entity, so in the world's
// air beside the faces around it), the brick value of its cell's faces of that direction, else
// of the first of ENTITY_STORE_CELLS cells behind it against that direction that holds one (the
// nearest world face facing the same way), else the missing-light chain's at the first voxel, then mixed by the shading normal (`store_value_by_normal`) whatever
// bit 14 says, and it counts in no store counter.
// Any other near hit (no face: a translucent hit, a ray from inside rock) is a
// fallback: its own emissive samples' running mean over the pixel's age, `1 / (age + 1)`, until
// the age reaches FALLBACK_CAP, then held, so a still fallback pixel holds still; it restarts
// where the pixel resets (no accepted history, no history, an edit box), and follows an
// emission-scale change at ALPHA. A far record past level 1's start has no emissive part: 0.
//
// A hit is reprojected from where it was in the frame before (`prev_world`: a moved entity
// part's voxel through the part's transform of the frame before, any other hit where it is)
// through the previous frame's view of the same index to a fractional pixel as if both
// frames' rays went through their pixels' centres (`reproject_centered`: a still camera maps
// each pixel onto itself whatever the jitter); each of its four bilinear taps is accepted when
// that pixel hit the same thing (both the world, or both the same entity instance:
// `same_thing`), with the same material, a normal within HISTORY_COS of this one, and a
// position within `HISTORY_DIST + HISTORY_DIST_PER_T t` voxels of that previous point. The
// accepted taps' history, moments and age are blended by their bilinear weights; with none
// accepted, the accepted pixel of the 3 x 3 around the nearest whose position lies nearest
// this hit's is taken alone, unless the hit is the world's and the nearest previous pixel
// showed an entity (the surface was hidden behind it); with none of those either, with no
// history (`Params.history` bit 0 clear), or with the hit inside an edit box dilated by
// one voxel, the pixel resets: age 0, accumulation this frame's sample. Otherwise the age is
// the taps' age plus one, capped at AGE_MAX. The direct part (rgba, the same blend on every
// channel) and the moments blend the new sample in at `max(ALPHA, 1 / (age + 1))`, a
// fallback's emissive part as above. On the frame LIGHTING_LIGHTS_CHANGED says the list of
// lights changed, or LIGHTING_SKY_CHANGED that the sky jumped (its key light turned by more
// than its radius, switched body or changed illuminance, or the sky was set or cleared; a
// drift sets neither), the direct part takes this frame's sample as it is: the light pass's
// estimate of each light is exact up to its shadow ray, so a light switched off, moved,
// recoloured or removed leaves nothing behind (and the moments take this frame's). The same
// rule holds for the direct part per pixel at a fresh pixel (light.wgsl: a shadow ray crossed
// a moving entity's box, or the hit is a moved part's), so a moving shadow or a moving part's
// lit face leaves no stale direct light; its moments blend as anywhere else, so the filter
// keeps a variance there.
//
// A cube face's pixel with no light of the list shaded (LIGHTING_DIRECT clear: the lamp off and
// the list empty; no cutaway, not the steps view) skips the reprojection: its emissive part is
// the store's and its direct part, moments and their history are zero (the frame the last
// light went took its sample, zero, at once, the list having changed), so it
// writes the store's value and zero moments. Its age is carried on the pixel: last frame's age at
// the same pixel plus one, 0 where the pixel would reset; a still camera maps each pixel onto
// itself, so there it is the reprojected age.
//
// Every value is pre-exposed (ADR-0033): the history read from last frame is rescaled by
// `exposure_ratio()` (the second moment by its square) before it blends, the accumulation's
// store is clamped at HDR_MAX, and the moments are of the luminance clamped at MOMENT_LUM_MAX
// and stored at most MOMENT_LUM_MAX and its square.

// Cells an entity hit's store read steps back for a face of its direction.
const ENTITY_STORE_CELLS: u32 = 4u;

@group(2) @binding(0) var hit_pos_in: texture_2d<f32>;
@group(2) @binding(1) var hit_info_in: texture_2d<u32>;
@group(2) @binding(2) var prev_pos_in: texture_2d<f32>;
@group(2) @binding(3) var prev_info_in: texture_2d<u32>;
@group(2) @binding(4) var irradiance_in: texture_2d<f32>;
@group(2) @binding(5) var prev_accum_in: texture_2d<f32>;
@group(2) @binding(6) var prev_moments_in: texture_2d<f32>;
@group(2) @binding(7) var accum_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(8) var moments_out: texture_storage_2d<rgba16float, write>;

@group(2) @binding(9) var<uniform> edits: Edits;
@group(2) @binding(10) var strata_in: texture_2d<f32>;
@group(2) @binding(11) var<storage, read> store: array<u32>;
@group(2) @binding(12) var<storage, read_write> counters: array<atomic<u32>, 10>;
@group(2) @binding(13) var direct_in: texture_2d<f32>;
@group(2) @binding(14) var prev_direct_in: texture_2d<f32>;
@group(2) @binding(15) var direct_out: texture_storage_2d<rgba16float, write>;
@group(2) @binding(16) var<storage, read> sky_e: array<vec4<f32>, 6>;
@group(2) @binding(17) var vis_in: texture_2d<f32>;
@group(2) @binding(18) var prev_pair_in: texture_2d<f32>;
@group(2) @binding(19) var pair_out: texture_storage_2d<rgba16float, write>;

// Whether this pipeline counts the store's reads into `counters` (the HUD's and
// `--read-missing`'s pipeline); off, `counters` is never written.
override COUNT_STORE: bool = false;

// The gradient's gain: lambda = |new - old| / max(new, old) reads 0.9 where light fell to a
// tenth, and a blend at 0.9 would keep a tenth of the old light; twice lambda, clamped, takes
// such a pixel to its new light at once.
const GRADIENT_GAIN: f32 = 2.0;
// Strata edge in pixels; gradient.wgsl's STRATUM.
const GRADIENT_STRATUM: f32 = 3.0;

// The gradient pass's lambdas at fractional pixel `q` of last frame, averaged over the 3 x 3
// strata around its stratum.
fn gradient_at(q: vec2<f32>) -> f32 {
    let s = vec2<i32>(floor(q / GRADIENT_STRATUM));
    let n = vec2<i32>(textureDimensions(strata_in));
    var sum = 0.0;
    var count = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let t = s + vec2<i32>(x, y);
            if (all(t >= vec2<i32>(0)) && all(t < n)) {
                sum += textureLoad(strata_in, t, 0).x;
                count += 1.0;
            }
        }
    }
    return sum / max(count, 1.0);
}

// The far normal's blend weight of this frame's hit where it is over one half (ADR-0042: a voxel
// smaller on screen than the blend's lower bound): set per pixel by `temporal` for a world
// cube-face hit, else 0. Over one half, the history test is the stair test (`history_agrees`).
var<private> stair_w: f32 = 0.0;

const ALPHA: f32 = 0.2;
// The age at which a fallback's emissive mean stops taking samples: 64 samples, its noise an
// eighth of one sample's, then held until the pixel resets.
const FALLBACK_CAP: f32 = 64.0;
// A held fallback's history is its heaviest tap's alone where that tap's bilinear weight is at
// least this: a still camera reprojects each pixel onto its own centre up to rounding, and the
// blend of four taps would re-round the stored half every frame.
const HELD_TAP_W: f32 = 0.999;
const AGE_MAX: f32 = 2047.0;
const HISTORY_COS: f32 = 0.8;
const HISTORY_DIST: f32 = 0.5;
const HISTORY_DIST_PER_T: f32 = 0.03;

// The visibility pair's functions, the history's agreement tests and `passes_filter` are pair.wgsl's.

@compute @workgroup_size(8, 8, 1)
fn temporal(@builtin(global_invocation_id) gid: vec3<u32>) {
    if (gid.x >= params.size.x || gid.y >= params.size.y) {
        return;
    }
    // `far` read here first, in uniform control flow (never true: at most three levels). On
    // llvmpipe the pass's later reads of `far` share this one's descriptor; without it the
    // first read sits deep in the key horizon's walk (`key_horizon_at` at the pair's far
    // estimate), the descriptor is held per lane, and a lane that never took that branch
    // reads it null (a SIGSEGV in lavapipe's JIT code).
    if (far.levels > 3u) {
        return;
    }
    let px = vec2<i32>(gid.xy);
    let hit_info = textureLoad(hit_info_in, px, 0);
    if ((hit_info.w & HIT_FOUND) == 0u) {
        textureStore(pair_out, px, vec4<f32>(0.0));
        textureStore(accum_out, px, vec4<f32>(0.0));
        textureStore(direct_out, px, vec4<f32>(0.0));
        textureStore(moments_out, px, vec4<f32>(0.0));
        return;
    }
    let rec = unpack_hit(textureLoad(hit_pos_in, px, 0), hit_info);
    // The emissive irradiance in rgb; the direct part in rgb, its luminance in a.
    var sample = textureLoad(irradiance_in, px, 0);
    var direct = textureLoad(direct_in, px, 0);
    // This frame's sky visibility sample, where the light pass cast the sky rays.
    let vis = textureLoad(vis_in, px, 0);
    var sky_cast = vis.a > 0.5;
    // A dig's face shown from its held value (`store_dig_held`): no later pass counts it as
    // cast, though the light pass's flag says so (the moments' w 2 at both writes below).
    var dig_held = false;
    // The pair where no ray was cast: the baked visibility at age `sky_history`, or none.
    var seed = vec4<f32>(0.0);
    // A reset pair's seed where the ray was cast (`pair_step`): the face's record visibility,
    // a stale ring brick's included, else the column test at the hit lifted into the air the
    // face looks into (`column_estimate`). The chain is not consulted.
    var estimate = -1.0;
    // The normal the column test lifts the hit along: the store face's, else the shading one.
    var lift_n = rec.n;
    // A cube face whose own cell holds a sky record (`rec_face`), and any store face's voxel,
    // face and face normal, for the cast path's term in the baked term's form.
    var rec_face = false;
    var rec_voxel = vec3<i32>(0);
    var rec_dir = 0u;
    var rec_nf = vec3<f32>(0.0);
    // A store face where no sky ray was cast whose sky term comes from the store or the prior
    // (`no_ray`): its voxel, face and face normal, for the term after the fade.
    var no_ray = false;
    var nr_voxel = vec3<i32>(0);
    var nr_face = 0u;
    var nr_nf = vec3<f32>(0.0);
    let fresh = sample.w > 0.5 && view_mode() != VIEW_STEPS;
    sample.w = 0.0;
    var stored = false;
    // The sky term's source (COUNT_STORE only; `SOURCE_*`), carried in the moments' w.
    var source = SOURCE_NONE;
    let on_entity = entity_reads_store(rec);
    if (reads_store(rec) || on_entity) {
        let ray = pixel_ray(gid.xy);
        var nf = vec3<f32>(0.0);
        var axis = rec.axis;
        if (on_entity) {
            let an = abs(rec.n);
            axis = select(select(2, 1, an.y >= an.z), 0, an.x >= an.y && an.x >= an.z);
            nf = select(vec3<f32>(0.0), sign(rec.n), axis_mask(axis));
        } else {
            nf = shadow_normal_of(rec, ray.d);
        }
        lift_n = nf;
        var voxel = store_voxel(rec.p, nf);
        let face = store_face(axis, nf);
        let head = store_head();
        var c = vec4<f32>(0.0);
        var shared_sky = vec2<f32>(0.0);
        if (on_entity) {
            c = store_brick_value(head, voxel, face);
            // An entity hit whose cell holds no face of its direction looks for the nearest that
            // does behind it, a cell at a time against that direction, before the chain.
            let step = vec3<i32>(nf) * (1 << head.shift);
            for (var k = 0u; k < ENTITY_STORE_CELLS && c.w == 0.0; k++) {
                voxel -= step;
                c = store_brick_value(head, voxel, face);
            }
            if (c.w == 0.0) {
                voxel = store_voxel(rec.p, nf);
            }
        } else {
            let bs = store_brick_value_and_sky(head, voxel, face, sky_on());
            c = bs.value;
            shared_sky = bs.sky;
        }
        var value = c;
        if (c.w == 0.0) {
            value = store_fallback(head, voxel, face);
        }
        if (COUNT_STORE && !on_entity) {
            if (c.w > 0.0) {
                atomicAdd(&counters[1], 1u);
            }
            if (c.w == 0.0) {
                atomicAdd(&counters[0], 1u);
                if (value.w > 0.0) {
                    atomicAdd(&counters[3], 1u);
                } else {
                    atomicAdd(&counters[4], 1u);
                }
            } else if ((store_table(head, vec3<i32>(voxel.x >> 6u, voxel.y >> 6u, voxel.z >> 6u)) & TABLE_COARSE) != 0u) {
                atomicAdd(&counters[2], 1u);
            }
        }
        stored = true;
        // The hit face's term is its brick value or, with none, the missing-light chain's.
        var e = value;
        if (((params.lighting & LIGHTING_STORE_BY_NORMAL) != 0u || on_entity) && any(rec.n != nf)) {
            e = store_value_by_normal(head, voxel, face, value, rec.n);
        }
        // The sky's term (ADR-0070) where no ray was cast: a face's baked visibility, else the
        // missing-light chain's, coloured by the sky now. An entity keeps its sky rays.
        if (!on_entity && sky_on()) {
            // Whether the light pass draws the sky ray here (mirror.wgsl's `sky_ray_drawn`): a
            // covered no-record face holds its value where it draws none.
            let drawn = sky_ray_drawn();
            var rv = shared_sky;
            // A dig's face whose direction its cell shares with a face the dig kept: the held
            // dig value kept beside the record (`store_dig_held`), shown as a record's with no
            // ray. The light pass, which holds no edit boxes, casts its sky rays there; this
            // pass does not show them.
            if (rv.y == 0.0) {
                rv = store_dig_held(head, voxel, face);
                if (rv.y > 0.0) {
                    sky_cast = false;
                    dig_held = true;
                }
            }
            rec_voxel = voxel;
            rec_dir = face;
            rec_nf = nf;
            if (rv.y > 0.0) {
                estimate = rv.x;
                rec_face = true;
            } else if (!no_record_holds(rec.p, nf, drawn)) {
                // The seeded hold, or a covered face under the held one (ADR-0118): the reset
                // pair's seed is the no-record value.
                estimate = no_record_value(head, vec3<i32>(rec_voxel.x >> 6u, rec_voxel.y >> 6u, rec_voxel.z >> 6u), face, rec.p, nf).x;
            }
            var sv = rv;
            if (sv.y == 0.0) {
                sv = store_sky_fallback(head, voxel, face, rec.p, nf, drawn);
            }
            if (COUNT_STORE) {
                source = sky_source(head, voxel, face, rec.p, nf, rv.y > 0.0, sv.y > 0.0, sky_cast);
            }
            if (sv.y > 0.0 && !sky_cast) {
                seed = vec4<f32>(sv.x, 0.0, sv.x, f32(max(sky.sky_history, 1u)));
                no_ray = true;
                nr_voxel = voxel;
                nr_face = face;
                nr_nf = nf;
            }
        }
        // The no-ray sky term joins the stored part after the history, at its faded value
        // (`no_ray_fade`); the return below, which keeps no history, takes it as it is.
        sample = vec4<f32>(e.xyz * exposure_now(), 0.0);
        if ((params.lighting & LIGHTING_DIRECT) == 0u && (params.flags & FLAG_CUTAWAY) == 0u
            && view_mode() != VIEW_STEPS) {
            var held = 0.0;
            if (light_history_at(gid.xy, rec) && !in_edit(rec.p)) {
                held = min(floor(textureLoad(prev_moments_in, px, 0).z + 0.5) + 1.0, AGE_MAX);
            }
            // A face's pixel is never fresh here (no light, no shadow ray); a moved part's is.
            let fresh_w = select(0.0, 1.0, fresh);
            let pass_mark = select(0.0, KIND_PASSES, passes_filter(rec, vis, true));
            var sky_term = vec3<f32>(0.0);
            if (no_ray) {
                sky_term = sky_baked_term(head, nr_voxel, nr_face, seed.x, rec, nr_nf);
            }
            var lit = sample.xyz + sky_term * exposure_now();
            if (dig_held && (params.lighting & LIGHTING_FILTER_OFF) != 0u) {
                lit = max(lit - sky_pair_term(sky_e, seed.x, vis.a, rec.n), vec3<f32>(0.0));
            }
            textureStore(accum_out, px, min(vec4<f32>(lit, fresh_w), vec4<f32>(HDR_MAX)));
            textureStore(direct_out, px, vec4<f32>(0.0));
            textureStore(moments_out, px, vec4<f32>(0.0, 0.0, held, select(1.0, 2.0, dig_held) + pass_mark + source_fraction(source, on_entity)));
            textureStore(pair_out, px, seed);
            return;
        }
    }
    // The light's ramp past level 1's start (`light_ramp_far`): a far record at weight `wr` < 1
    // shows the far estimate's sky term and key at `wr` and the store's light at `1 - wr`, each
    // where the store answers. The far parts keep their histories: the sky term downstream
    // (`sky_pair_term`'s callers), the key the frame's sample. The store's parts
    // (`ramp_store`) are the stored part, written whole each frame and passed around the filter
    // (the moments' w 1), as inside `s`: no history carries them across the turn at `s`.
    let wr = light_ramp_far(rec);
    var ramp = RampStore();
    if (wr < 1.0) {
        ramp = ramp_store_light(
            rec,
            shadow_normal_of(rec, pixel_ray(gid.xy).d),
            wr,
            vis.z > 0.5 * KEY_FROM_STORE,
        );
    }
    var ramp_store = ramp.light * exposure_now();
    // The filtered part's luminance: the direct part's, and a fallback's emissive part.
    let l = min(select(luminance(sample.xyz), 0.0, stored) + direct.w, MOMENT_LUM_MAX);
    var accum = sample;
    var acc_direct = direct;
    var moments = vec2<f32>(l, l * l);
    var age = 0.0;
    // The visibility pair's history and whether it is taken; the direct part's and its
    // moments' blend weights and the moments' history, for the pair's term (1, 1 and none at a
    // reset pixel).
    var hp = vec4<f32>(0.0);
    var h_accum = vec3<f32>(0.0);
    var accepted = false;
    var still_blend = 1.0;
    var a_direct = 1.0;
    var a_mom = 1.0;
    var m_hist = vec2<f32>(0.0);
    // The key slot's sources among the taps taken (a bit per `KEY_SRC_*`): two or more and the
    // blend of the slot is no value of either, so it holds no history.
    var key_srcs = 0u;
    // The heaviest tap's weight and its key slot, unblended.
    var slot_w = 0.0;
    var slot_y = 0.0;
    let hist = light_history_at(gid.xy, rec)
        || (sky_cast && stored && !on_entity && !rec_face && (params.history & 1u) != 0u);
    if (rec.found && hist && !in_edit(rec.p)) {
        let vi = view_of(gid.xy);
        if (!rec.entity && rec.axis >= 0 && normal_mode() == NORMAL_FACE
            && (params.lighting & LIGHTING_HOOK_NO_STAIR) == 0u) {
            stair_w = far_normal_weight(params.views[vi], rec.t);
        }
        let pp = prev_world(rec);
        // A world hit at a still camera tests its own pixel's previous hit without the
        // material and normal tests (`history_agrees`).
        let still = !rec.entity && view_still(params.prev_views[vi], params.views[vi]);
        let full = reproject_centered(params.prev_views[vi], params.views[vi].jitter, pp);
        let q = full - 0.5;
        let base = vec2<i32>(floor(q));
        let f = q - floor(q);
        var w_sum = 0.0;
        var h = vec4<f32>(0.0);
        var hd = vec4<f32>(0.0);
        var m = vec3<f32>(0.0);
        // The accepted tap of the largest weight and its history: a held fallback copies it
        // where it carries nearly all the weight, so a still pixel's value is not re-rounded.
        var best_w = 0.0;
        var best_h = vec3<f32>(0.0);
        let tol = HISTORY_DIST + HISTORY_DIST_PER_T * rec.t;
        for (var i = 0; i < 4; i++) {
            let o = vec2<i32>(i & 1, i >> 1);
            let tap = base + o;
            if (!in_frame(tap)) {
                continue;
            }
            let prev = unpack_hit(textureLoad(prev_pos_in, tap, 0), textureLoad(prev_info_in, tap, 0));
            if (!history_agrees(prev, rec, pp, tol, still && all(tap == px))) {
                continue;
            }
            let wx = select(1.0 - f.x, f.x, o.x == 1);
            let wy = select(1.0 - f.y, f.y, o.y == 1);
            let w = wx * wy;
            w_sum += w;
            let ht = textureLoad(prev_accum_in, tap, 0);
            h += w * ht;
            hd += w * textureLoad(prev_direct_in, tap, 0);
            let tp = textureLoad(prev_pair_in, tap, 0);
            hp += w * tp;
            if (w > 0.0) {
                key_srcs |= 1u << u32(key_slot_decode(tp.y).y);
                if (w > slot_w) {
                    slot_w = w;
                    slot_y = tp.y;
                }
            }
            if (w > best_w) {
                best_w = w;
                best_h = ht.xyz;
            }
            m += w * textureLoad(prev_moments_in, tap, 0).xyz;
        }
        // Load `near` history lazily only when the bilinear taps failed (`w_sum <= 1e-3`).
        // A world hit whose nearest previous pixel showed an entity was hidden behind it, so no
        // neighbour's history is borrowed. In the 3 x 3 fallback, load the four history textures
        // once for the winning tap after the loop (Plan 0149 Phase 2).
        var near_prev = HitRecord();
        var near_loaded = false;
        let near = vec2<i32>(floor(q + 0.5));
        if (w_sum <= 1e-3) {
            var hidden = false;
            if (in_frame(near) && !rec.entity) {
                near_prev = unpack_hit(textureLoad(prev_pos_in, near, 0), textureLoad(prev_info_in, near, 0));
                near_loaded = true;
                hidden = near_prev.found && !same_thing(near_prev, rec);
            }
            if (!hidden) {
                // No bilinear tap agrees: the best-agreeing pixel of the 3 x 3 around the nearest
                // (the nearest position), so a jittered hit beside a face's edge finds its face.
                var best = tol;
                var best_tap = vec2<i32>(-1);
                for (var i = 0; i < 9; i++) {
                    let tap = near + vec2<i32>(i % 3 - 1, i / 3 - 1);
                    if (!in_frame(tap)) {
                        continue;
                    }
                    let prev = unpack_hit(textureLoad(prev_pos_in, tap, 0), textureLoad(prev_info_in, tap, 0));
                    let d = distance(prev.p, pp);
                    if (!history_agrees(prev, rec, pp, best, still && all(tap == px))) {
                        continue;
                    }
                    best = d;
                    best_tap = tap;
                }
                if (best_tap.x >= 0) {
                    w_sum = 1.0;
                    h = textureLoad(prev_accum_in, best_tap, 0);
                    hd = textureLoad(prev_direct_in, best_tap, 0);
                    hp = textureLoad(prev_pair_in, best_tap, 0);
                    key_srcs = 0u;
                    best_w = 1.0;
                    best_h = h.xyz;
                    m = textureLoad(prev_moments_in, best_tap, 0).xyz;
                }
            }
        }
        if (COUNT_STORE) {
            atomicAdd(&counters[5], 1u);
            if (w_sum <= 1e-3) {
                if (!near_loaded && in_frame(near)) {
                    near_prev = unpack_hit(textureLoad(prev_pos_in, near, 0), textureLoad(prev_info_in, near, 0));
                }
                count_rejection(near_prev, rec, still && all(near == px));
            }
        }
        if (w_sum > 1e-3) {
            let ratio = exposure_ratio();
            h = h / w_sum * ratio;
            hd = hd / w_sum * ratio;
            hp = hp / w_sum;
            accepted = true;
            m = vec3<f32>(m.xy / w_sum * vec2<f32>(ratio, ratio * ratio), m.z / w_sum);
            age = min(floor(m.z + 0.5) + 1.0, AGE_MAX);
            // A fallback's emissive part: the running mean, held from FALLBACK_CAP samples.
            // Within an emission-scale change's frames (Params.lighting bit 8) it blends at no
            // less than ALPHA, so a held mean follows the new emission.
            var a_emissive = select(1.0 / (age + 1.0), 0.0, age >= FALLBACK_CAP);
            if ((params.lighting & LIGHTING_EMISSION_CHANGED) != 0u) {
                a_emissive = max(a_emissive, ALPHA);
            }
            var a = max(ALPHA, 1.0 / (age + 1.0));
            var grad_lambda = 0.0;
            if ((params.lighting & LIGHTING_GRADIENT) != 0u) {
                // Where the lamp's light changed, the new sample weighs as much as the change.
                grad_lambda = clamp(GRADIENT_GAIN * gradient_at(q + 0.5), 0.0, 1.0);
                a = max(a, grad_lambda);
                age = floor(age * (1.0 - grad_lambda) + 0.5);
            }
            // The moments blend at `a` but at a fresh pixel: a moving part's every pixel is
            // fresh while it moves, and moments taken as they are hold no variance, which shuts
            // the filter's luminance weight on its fallback's emissive part.
            var a_moments = a;
            let reset = (params.lighting & (LIGHTING_LIGHTS_CHANGED | LIGHTING_SKY_CHANGED)) != 0u;
            if (reset) {
                a_moments = 1.0;
            }
            if (reset || fresh) {
                a = 1.0;
            }
            var e_fallback = mix(h.xyz, sample.xyz, a_emissive);
            if (a_emissive == 0.0 && best_w >= HELD_TAP_W) {
                e_fallback = best_h * ratio;
            }
            // A far record that reads no store draws no emissive sample: it shows that 0 at any
            // history, so a store face's light reprojected onto it when it turned far is not held.
            let e_new = select(e_fallback, sample.xyz, stored || rec.level > 0u);
            accum = vec4<f32>(e_new, 0.0);
            h_accum = h.xyz;
            // The direct part keeps no history in motion (`still_n == 0`). While still
            // (`still_n > 0`) with no light/sky reset or entity motion, decay the blend weight as
            // `1 / min(still_n + 1, 32)` so 8-phase FSR 2 jitter converges cleanly across all F4
            // profiles instead of oscillating at `ALPHA`; only a real gradient kill (`> ALPHA`)
            // overrides the decay so sub-`ALPHA` jitter noise does not create a cliff at `0.0`
            // (Plan 0153 close fix).
            let still_n = f32(params.history >> 16u);
            var a_d = max(a, 1.0 / (still_n + 1.0));
            if (still_n > 0.0 && !reset && !fresh) {
                let s = 1.0 / min(still_n + 1.0, 32.0);
                a_d = select(s, max(s, grad_lambda), grad_lambda > ALPHA);
                still_blend = a_d;
            }
            acc_direct = mix(hd, direct, a_d);
            moments = mix(m.xy, vec2<f32>(l, l * l), a_moments);
            a_direct = a_d;
            a_mom = a_moments;
            m_hist = m.xy;
        }
    }
    // The visibility pair, and its sky term where the rays were cast. The direct part does not
    // take the sky term: the filter's input (atrous.wgsl `variance`) and the composite's
    // unfiltered sum add it from this frame's pair, so its only history is the pair's, and the
    // switch between the stored part and the ray at the stale bit has no second history to lag
    // behind it. Its luminance joins the moments, so the filter's variance counts it. The key
    // light's term, sampled every frame where the key light is on, joins the direct part.
    // A record's value seeds a reset pair at SEED_AGE (FADE_F under
    // LIGHTING_HOOK_SEED_STALE_F where the face's record is stale, the ray cast at it), the
    // column's or the seeded no-record value (`no_record_value`) at SEED_COLUMN.
    var pair = seed;
    let far_rec = rec.level > 0u && !reads_store(rec);
    var t_sky = vec3<f32>(0.0);
    if (far_rec && sky_on() && sky.sky_rays > 0u) {
        // Deterministic level_columns horizon sky folded into `accum` (`vis.a == 0`) so its
        // normal-weighted irradiance averages cleanly with `h_accum` across 8-phase jitter at
        // rest and matches near stored pixels across the dissolve band (Plan 0153 Phase 3).
        let far_nf = shadow_normal_of(rec, pixel_ray(gid.xy).d);
        let fs = far_sky_horizon(rec.p, rec.n, far_nf, rec.level);
        let t_far = fs * sky_open_by_normal_in(sky_e, rec.n) * exposure_now();
        let far_sky_share = select(1.0, wr, ramp.sky);
        let far_acc = ramp_store + t_far * far_sky_share;
        let sky_val = select(fs, mix(hp.x, fs, still_blend), still_blend < 1.0);
        pair = vec4<f32>(sky_val, 0.0, fs, f32(max(sky.sky_history, 1u)));
        accum = vec4<f32>(select(far_acc, mix(h_accum, far_acc, still_blend), still_blend < 1.0), accum.w);
        t_sky = t_far * far_sky_share;
    } else if (far_rec) {
        if (wr < 1.0) {
            accum = vec4<f32>(accum.xyz + ramp_store, accum.w);
        }
    } else if (sky_cast) {
        let stale_f = rec_face && (params.lighting & LIGHTING_HOOK_SEED_STALE_F) != 0u;
        let seed_age = select(select(SEED_AGE, FADE_F, stale_f), SEED_COLUMN, !rec_face);
        let pair_reset = !accepted || floor(hp.w + 0.5) < 1.0
            || (params.lighting & LIGHTING_SKY_CHANGED) != 0u;
        if (pair_reset && estimate < 0.0) {
            estimate = column_estimate(rec.p, lift_n);
        }
        pair = pair_step(vis.x, hp, accepted, estimate, seed_age);
        if (rec_face && sky_on() && dig_ring_held(hist)) {
            // A stale ring face under the dig hold: its record's estimate at the cap, so the term
            // below stays its record's baked term until the re-bake lands.
            pair = vec4<f32>(estimate, 0.0, estimate, f32(max(sky.sky_history, 1u)));
        }
    }
    if (no_ray) {
        // The no-ray value rides one fade.
        let fx = no_ray_fade(seed.x, hp, accepted, seed.w);
        pair = vec4<f32>(fx.x, pair.y, fx.x, fx.y);
    }
    if (no_ray) {
        let t_nr = sky_baked_term(store_head(), nr_voxel, nr_face, pair.x, rec, nr_nf);
        let cur_acc = accum.xyz + t_nr * exposure_now();
        let fading = pair.w > seed.w + 0.5 || hp.w > seed.w + 0.5;
        let em_chg = (params.lighting & LIGHTING_EMISSION_CHANGED) != 0u;
        let avg_nr = still_blend < 1.0 && !fading && !em_chg && !on_entity;
        accum = vec4<f32>(select(cur_acc, mix(h_accum, cur_acc, still_blend), avg_nr), accum.w);
    }
    if (!far_rec) {
        t_sky = sky_pair_term(sky_e, pair.x, vis.a, rec.n);
        if (wr < 1.0) {
            // Where the store holds no sky answer the far term's share comes back by the stored
            // part, so the callers' `wr` leaves the sum whole.
            if (!ramp.sky) {
                ramp_store += t_sky * (1.0 - wr);
            }
            t_sky *= wr;
            accum = vec4<f32>(accum.xyz + ramp_store, accum.w);
        }
    }
    // The moments' w: 0 a pixel the filter takes whole, 1 a stored pixel or a far record in the
    // ramp (its stored part passes around the filter), 2 a stored pixel whose pair's sky term
    // passes around it too.
    var kind = select(select(0.0, 1.0, stored || wr < 1.0), 2.0, far_rec && sky_on() && sky.sky_rays > 0u);
    if (sky_cast && rec_face && sky_on() && (params.lighting & LIGHTING_HOOK_SKY_RAY_ALWAYS) == 0u
        && pair.w >= f32(max(sky.sky_history, 1u))) {
        // A stale ring face whose pair holds the record's estimate: its term in the baked
        // term's form with the pair's mean as the face's own visibility, carried by the stored
        // part as the baked term is. With the filter off the composite adds `sky_pair_term`
        // from the pair, so the stored part carries the difference.
        let t_baked = sky_baked_term(store_head(), rec_voxel, rec_dir, pair.x, rec, rec_nf) * exposure_now();
        if ((params.lighting & LIGHTING_FILTER_OFF) != 0u) {
            accum = vec4<f32>(max(accum.xyz + t_baked - t_sky, vec3<f32>(0.0)), accum.w);
        } else {
            accum = vec4<f32>(accum.xyz + t_baked, accum.w);
            kind = 2.0;
        }
        t_sky = t_baked;
    }
    if (dig_held) {
        // Its stored part carries the held value's baked term (`no_ray`); with the filter off
        // the composite adds the pair's term by the light pass's flag, so it carries the
        // difference, as the stale ring face does.
        if ((params.lighting & LIGHTING_FILTER_OFF) != 0u) {
            accum = vec4<f32>(max(accum.xyz - t_sky, vec3<f32>(0.0)), accum.w);
        }
        kind = 2.0;
    }
    var t_key = vec3<f32>(0.0);
    if (vis.z > 0.5 * KEY_FROM_STORE) {
        let key_cast = vis.z > 2.0 * KEY_FROM_STORE;
        let g = key_slot_decode(hp.y);
        // A slot blended from taps of two sources holds no history: a far pixel takes this
        // frame's sample, a store pixel its far estimate at once.
        let reset = !accepted || fresh || u32(g.y) == KEY_SRC_NONE || countOneBits(key_srcs) > 1u;
        // A slot whose taps are a landing's fade and this frame's far source alone takes its
        // heaviest tap's slot, unblended (a blend across the two tags decodes to neither): a
        // fade fades on toward the far estimate, the far source's own value holds it. Every
        // other mix resets (rule B).
        let fade_mix = (key_srcs & (1u << KEY_SRC_FADE)) != 0u && countOneBits(key_srcs) == 2u;
        // The far estimate (ADR-0079) at a cube face: the record
        // where fresh (not under LIGHTING_KEY_COLUMN), else the column map's horizon; read
        // where no ray was cast, inside the far normal's band, and to seed a reset mean.
        let far_on = stored && !on_entity;
        let w = far_normal_weight(params.views[view_of(gid.xy)], rec.t);
        var k_far = -1.0;
        var far_src = KEY_SRC_RECORD;
        if (far_on && (!key_cast || w > 0.0 || reset)) {
            var key_store = vec2<f32>(0.0);
            if ((params.lighting & LIGHTING_KEY_COLUMN) == 0u) {
                key_store = store_key_visibility(
                    store_head(),
                    store_voxel(rec.p, lift_n),
                    store_face(rec.axis, lift_n),
                    rec.n,
                );
            }
            k_far = key_store.x;
            if (key_store.y == 0.0) {
                let near = select(-1.0, vis.y, vis.z < 2.0 * KEY_FROM_STORE && vis.z > 1.25 * KEY_FROM_STORE);
                let f = key_cover_far(rec.p, lift_n, near);
                k_far = f.x;
                far_src = u32(f.y);
                // The near cover's answer and the term carry the levels' horizon already.
            } else {
                k_far *= key_levels_visibility(rec.p, lift_n);
            }
        }
        var k = 0.0;
        var lit = -1.0; // The store's lit value where it answers (far, handoff), else -1.
        if (key_cast && key_approach_at(rec)) {
            // The approach penumbra (ADR-0079's near): the frame's value as it is, no mean, so
            // a reset changes nothing. The slot needs no history for it, so inside the band it
            // carries the far estimate through its landing's fade, as at a pixel with no ray.
            k = vis.y;
            pair.y = vis.y;
            if (k_far >= 0.0 && w > 0.0) {
                let fade = fade_mix && accepted && !fresh && (key_srcs & (1u << far_src)) != 0u;
                let f = key_far_fade(k_far, far_src, select(hp.y, slot_y, fade), !reset || fade);
                pair.y = f.y;
                let step = (params.lighting & LIGHTING_KEY_STEP) != 0u;
                k = select(mix(vis.y, f.x, w), select(vis.y, f.x, w >= 0.5), step);
            }
        } else if (key_cast) {
            // Under the far estimate every mean is seeded (the horizon always answers), so the
            // seed's weight holds from the reset on.
            let seed = select(-1.0, max(k_far, 0.0), far_on);
            pair.y = key_mean(vis.y, g.x, age, reset, seed);
            k = pair.y;
            if (k_far >= 0.0 && w > 0.0) {
                let step = (params.lighting & LIGHTING_KEY_STEP) != 0u;
                k = select(mix(pair.y, k_far, w), select(pair.y, k_far, w >= 0.5), step);
            }
        } else if (k_far >= 0.0) {
            // No ray: the far estimate with no screen history, one fade at a source's switch.
            let fade = fade_mix && accepted && !fresh && (key_srcs & (1u << far_src)) != 0u;
            let f = key_far_fade(k_far, far_src, select(hp.y, slot_y, fade), !reset || fade);
            // The entities' share of the key light (ADR-0117): this frame's, from the light
            // pass, on the shown value alone; the slot keeps the world's.
            let tagged = vis.z > 0.5 * KEY_FROM_STORE && vis.z < 0.875 * KEY_FROM_STORE;
            k = f.x * select(1.0, vis.y, tagged);
            pair.y = f.y;
        } else if (rec.level > 0u) {
            // A far record: the store's lit value the hit pass read (`rec.lit`), no history;
            // under the reading hook LightHooks::far_lit, the visibility 1 on its shading normal.
            let hook = (params.lighting2 & LIGHTING2_HOOK_FAR_LIT) != 0u;
            lit = select(select(rec.lit, 0.0, sky.key_dir.z <= 0.0), max(dot(rec.n, sky.key_dir), 0.0), hook);
            pair.y = key_slot_encode(clamp(lit, 0.0, 1.0), KEY_SRC_HORIZON);
        }
        let handoff = select(0.0, term_handoff(rec.t), rec.level == 0u && !on_entity);
        if (handoff > 0.0 && sky.key_dir.z > 0.0) {
            // The handoff: toward level 1's lit value, so at its start both sides hold one.
            let ray = pixel_ray(gid.xy);
            let nf = shadow_normal_of(rec, ray.d);
            let lr = lit_read(rec.p, nf, ray.d, 1u, rec.t, sky.key_dir, 0.0);
            var far_lit = lr.lit;
            if (!lr.found) {
                far_lit *= key_walk_visibility(rec.p, nf, 1u);
            }
            lit = mix(k * max(dot(rec.n, sky.key_dir), 0.0), far_lit, handoff);
        }
        if (ramp.key.y > 0.0 && lit >= 0.0) {
            lit = mix(ramp.key.x * max(dot(rec.n, sky.key_dir), 0.0), lit, wr);
        } else if (ramp.key.y > 0.0) {
            k = mix(ramp.key.x, k, wr);
        }
        if (lit >= 0.0) {
            t_key = key_light_at(rec.p, sky.key_dir) * lit * exposure_now();
        } else {
            t_key = key_light_at(rec.p, rec.n) * k * exposure_now();
        }
    }
    if (any(t_key > vec3<f32>(0.0))) {
        acc_direct += a_direct * vec4<f32>(t_key, luminance(t_key));
    }
    let t = select(t_sky, vec3<f32>(0.0), kind > 1.5) + t_key;
    if (any(t > vec3<f32>(0.0))) {
        let l2 = min(l + luminance(t), MOMENT_LUM_MAX);
        moments = mix(m_hist, vec2<f32>(l2, l2 * l2), a_mom);
    }
    textureStore(pair_out, px, pair);
    accum.w = select(0.0, 1.0, fresh);
    textureStore(accum_out, px, min(accum, vec4<f32>(HDR_MAX)));
    textureStore(direct_out, px, min(acc_direct, vec4<f32>(HDR_MAX)));
    // The moments of a luminance at most MOMENT_LUM_MAX: the rescaled history can carry them
    // past it, and the second moment's bound, 65 025, is still a finite half.
    let m_max = vec2<f32>(MOMENT_LUM_MAX, MOMENT_LUM_MAX * MOMENT_LUM_MAX);
    let pass_mark = select(0.0, KIND_PASSES, passes_filter(rec, vis, stored));
    textureStore(moments_out, px, vec4<f32>(min(moments, m_max), age, kind + pass_mark + source_fraction(source, on_entity)));
}
