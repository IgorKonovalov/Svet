//! The store's record words and their codecs: tone levels, the RGB9E5 pack, the brick and
//! block words and flags. Pure CPU.

use super::*;

/// The stop's standard error, in display levels.
pub(crate) const BAKE_SE: f32 = 0.5;

/// The exposure the stop reads the display at (the owner's windows' fixed exposure).
pub(crate) const BAKE_EXPOSURE: f32 = 8.0;

/// The word of the pool's chunk table.
pub(crate) const STORE_TABLE: u64 = 16;

/// A chunk table word's flag: the chunk's block is the live queue's coarse pass, refined later.
/// The block's first word is [`TABLE_FIRST`]'s bits.
pub(crate) const TABLE_COARSE: u32 = 1 << 31;

/// A chunk table word's flag: the light pass runs the block's landing fade (ADR-0108), set
/// with the block's put and cleared at the fade's end. A tap reads a block's fade words only
/// under it: the table word is one every tap reads, a block's head is not.
pub(crate) const TABLE_FADING: u32 = 1 << 30;

/// A chunk table word's bits holding its block's first word (a pool is under 2^30 words).
pub(crate) const TABLE_FIRST: u32 = !(TABLE_COARSE | TABLE_FADING);

/// The words of a block's directory.
pub(crate) const DIRECTORY_WORDS: u64 = CHUNK_BRICKS as u64;

/// The `u32` words of one face in the working buffer (`BakeFace` in `bake.wgsl`).
pub(crate) const FACE_WORDS: usize = 22;

/// The bytes of one face in the working buffer.
pub(crate) const FACE_BYTES: u64 = FACE_WORDS as u64 * 4;

/// The display's level, 0 to 255, of luminance `l` at unit exposure: `tone.wgsl`'s ACES and 2.2
/// encode at `BAKE_EXPOSURE`, unrounded.
pub fn tone_level(l: f64) -> f64 {
    let x = (l * f64::from(BAKE_EXPOSURE)).max(0.0);
    let m = ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0);
    m.powf(1.0 / 2.2) * 255.0
}

/// The standard error, in display levels, of the mean of `n` samples whose luminances sum to `sum`
/// and whose squares sum to `sum2`.
pub(crate) fn se_levels(n: u64, sum: f64, sum2: f64) -> f64 {
    if n == 0 {
        return f64::INFINITY;
    }
    let n = n as f64;
    let mean = sum / n;
    let se = ((sum2 / n - mean * mean).max(0.0) / n).sqrt();
    0.5 * (tone_level(mean + se) - tone_level((mean - se).max(0.0)))
}

/// `c` as an `rgb9e5` word: 9-bit mantissas over a shared exponent, red in the low bits, the
/// exponent (bias 15) in the top five.
pub(crate) fn rgb9e5_pack(c: [f32; 3]) -> u32 {
    const MAX: f32 = 65408.0;
    let c = c.map(|v| if v.is_nan() { 0.0 } else { v.clamp(0.0, MAX) });
    let top = c[0].max(c[1]).max(c[2]);
    if top <= 0.0 {
        return 0;
    }
    let e2 = (top.to_bits() >> 23) as i32 - 127;
    let mut exp = e2.max(-16) + 1 + 15;
    let mut scale = 2f64.powi(exp - 24);
    if (f64::from(top) / scale + 0.5).floor() >= 512.0 {
        exp += 1;
        scale *= 2.0;
    }
    let m = c.map(|v| (f64::from(v) / scale + 0.5).floor() as u32);
    m[0] | m[1] << 9 | m[2] << 18 | (exp as u32) << 27
}

/// The value of an `rgb9e5` word.
pub fn rgb9e5_unpack(w: u32) -> [f32; 3] {
    let scale = 2f64.powi((w >> 27) as i32 - 24);
    [w & 511, (w >> 9) & 511, (w >> 18) & 511].map(|m| (f64::from(m) * scale) as f32)
}

/// Words of a brick-level cell's record: six direction values in `rgb9e5_pack`, face order, then
/// `material | direction mask << 16`, the mask's bit `face` set where the cell has a face
/// of that direction, then two words of sky visibility (ADR-0070): direction `face`'s `u8` at
/// byte `face % 4` of word `7 + face / 4`, with `VIS_BAKED` (bit 16), `SKY_STALE` (bit 17),
/// `TIER_SHIFT` (bits 18..19) and `DIG_HELD` (bits 20..25) in the second; then two words of
/// chromatic sky tint (`TINT_WORD`, ADR-0131): faces `0..3` in word 9 and faces `3..6` plus
/// `SKY_TINT_BAKED` (bit 31) in word 10, each face packed as 10-bit `R3G4B3` chromaticity
/// `T_sky(f) / m_f` (both words 0 on unglazed cells). A brick's record is its cells' records in
/// cell order (`record_words`): one cell of 8 voxels, or eight of 4 (`x + 2 y + 4 z`).
pub const BRICK_WORDS: usize = 11;

/// A record's first sky visibility word.
pub(crate) const VIS_WORD: usize = 7;

/// The second sky visibility word's flag: the record's visibilities were baked under a sky.
pub(crate) const VIS_BAKED: u32 = 1 << 16;

/// The second sky visibility word's flag: a dig's ring holds the brick (ADR-0070), so its
/// visibilities predate the edit until its re-bake lands, whose record clears it. The light
/// pass casts the sky rays at a face of a record with it.
pub(crate) const SKY_STALE: u32 = 1 << 17;

/// A record's first chromatic sky tint word (`r[9..11]`, ADR-0131): word 9 packs faces `0..3` as
/// three 10-bit `R3G4B3` chromaticities (`bits 0..30`); word 10 packs faces `3..6` (`bits 0..30`)
/// and [`SKY_TINT_BAKED`] (`bit 31`). Both words stay 0 on unglazed cells.
pub(crate) const TINT_WORD: usize = 9;

/// The second sky tint word's flag (`r[TINT_WORD + 1]`, ADR-0131): set when any face of the cell
/// carries a non-neutral chromatic sky tint from `TRANSLUCENT` glass. Clear on unglazed cells.
pub(crate) const SKY_TINT_BAKED: u32 = 1 << 31;

/// The neutral 10-bit `R3G4B3` chromaticity `(1.0, 1.0, 1.0)`: `7 | (15 << 3) | (7 << 7)`.
pub(crate) const TINT_NEUTRAL: u32 = 0x3FF;

/// The record's tier (ADR-0080): two bits of the second visibility word's free bits, 0 at the
/// settings' count (the live queue's near tier, and every one-off bake), [`TIER_MID`] at its
/// mid count, [`TIER_FAR`] at its far or coarse count. The reads mask them off.
pub(crate) const TIER_SHIFT: u32 = 18;

/// [`TIER_SHIFT`]'s mid tier.
pub(crate) const TIER_MID: u8 = 1;

/// [`TIER_SHIFT`]'s far tier.
pub(crate) const TIER_FAR: u8 = 2;

/// The tier bits of the cell record `r` (`TIER_SHIFT`).
pub fn record_tier(r: &[u32]) -> u8 {
    ((r[VIS_WORD + 1] >> TIER_SHIFT) & 3) as u8
}

/// Bit offset of the six `DIG_HELD` face marks (`bits 20..25`, ADR-0131) in `r[VIS_WORD + 1]`.
pub(crate) const DIG_HELD_SHIFT: u32 = 20;

/// Unit direction `d` as one word: its octahedral map, `x` in the low 16 bits, `y` in the
/// high, each in [-1, 1] over `1..=65535` so that no direction packs to 0 (none).
#[cfg(test)]
pub(crate) fn pack_direction(d: [f32; 3]) -> u32 {
    let l = d[0].abs() + d[1].abs() + d[2].abs();
    if l.is_nan() || l <= 0.0 {
        return 0;
    }
    let (mut x, mut y) = (d[0] / l, d[1] / l);
    if d[2] < 0.0 {
        let (ox, oy) = (x, y);
        x = (1.0 - oy.abs()) * if ox >= 0.0 { 1.0 } else { -1.0 };
        y = (1.0 - ox.abs()) * if oy >= 0.0 { 1.0 } else { -1.0 };
    }
    let q = |v: f32| ((v.clamp(-1.0, 1.0) * 32767.0).round() as i32 + 32768) as u32;
    q(x) | q(y) << 16
}

/// The unit direction of a `pack_direction` word; `None` for 0.
pub fn unpack_direction(w: u32) -> Option<[f32; 3]> {
    if w == 0 {
        return None;
    }
    let u = |b: u32| (b as i32 - 32768) as f32 / 32767.0;
    let (mut x, mut y) = (u(w & 0xFFFF), u(w >> 16));
    let z = 1.0 - x.abs() - y.abs();
    if z < 0.0 {
        let (ox, oy) = (x, y);
        x = (1.0 - oy.abs()) * if ox >= 0.0 { 1.0 } else { -1.0 };
        y = (1.0 - ox.abs()) * if oy >= 0.0 { 1.0 } else { -1.0 };
    }
    let n = (x * x + y * y + z * z).sqrt();
    Some([x / n, y / n, z / n])
}

/// Sky rays a brick direction draws at most in the bake (ADR-0070's `SKY_BAKE_RAYS`, a guess:
/// the binomial standard deviation at a half open sky is 1/32).
pub const SKY_BAKE_RAYS: u32 = 256;

/// Sky rays a brick direction draws at most in a far-tier record ([`TIER_FAR`], ADR-0080 rule
/// 2): the sky channel follows the tier where a voxel spans under the far-normal band's bottom
/// (a guess: the binomial standard deviation at a half open sky is 1/16).
pub(crate) const SKY_FAR_RAYS: u32 = 64;

/// Encodes a linear sky visibility in `[0, 1]` to a perceptual `u8` (`round(sqrt(v) * 255)`):
/// gives 255x finer resolution in dark interiors (`0 -> 0.004` spans 16 levels instead of a
/// single `0/1` cliff) while keeping `+0 B` store size and exact `0`/`1` endpoints (Plan 0155
/// Phase 4b).
pub(crate) fn encode_sky_byte(v: f32) -> u32 {
    (v.clamp(0.0, 1.0).sqrt() * 255.0).round() as u32
}

/// Decodes a perceptual sky visibility byte (`encode_sky_byte`) back to linear `[0, 1]`.
pub(crate) fn decode_sky_byte(b: u32) -> f32 {
    let x = (b & 255) as f32 / 255.0;
    x * x
}

/// Direction `face`'s sky visibility in [0, 1] of record `r`, `None` where it was baked with no
/// sky or lacks the direction.
pub fn record_visibility(r: &[u32], face: usize) -> Option<f32> {
    if r[VIS_WORD + 1] & VIS_BAKED == 0 || (r[6] >> (16 + face)) & 1 == 0 {
        return None;
    }
    Some(decode_sky_byte(r[VIS_WORD + face / 4] >> (8 * (face % 4))))
}

/// Bits `20..25` of `r[VIS_WORD + 1]` that mark the directions whose sky byte holds a dig's held
/// value for the dig's faces alone (bit `DIG_HELD_SHIFT + face`, ADR-0082, ADR-0131): a direction
/// whose kept faces read no sky value from the record. `pair.wgsl`'s `store_dig_held` reads the
/// same bits.
#[cfg(test)]
pub(crate) const DIG_HELD: u32 = 0x3F << DIG_HELD_SHIFT;

/// Direction `face`'s sky visibility of record `r` as a dig's face inside a held dig box reads
/// it (the boxes the frame keeps for a dig, dilated by one voxel): [`record_visibility`], else
/// the dig's held value where `DIG_HELD` marks the direction, also in a record a later dig's ring
/// marks `SKY_STALE`; `None` for neither.
pub fn record_dig_visibility(r: &[u32], face: usize) -> Option<f32> {
    if let Some(v) = record_visibility(r, face) {
        return Some(v);
    }
    let marked = (r[VIS_WORD + 1] >> (DIG_HELD_SHIFT + face as u32)) & 1 != 0;
    marked.then(|| decode_sky_byte(r[VIS_WORD + face / 4] >> (8 * (face % 4))))
}

/// Whether record `r`'s visibilities are marked `SKY_STALE` (a dig's ring before its
/// re-bake lands).
pub fn record_sky_stale(r: &[u32]) -> bool {
    r[VIS_WORD + 1] & SKY_STALE != 0
}

/// The two visibility words of six fractions in [0, 1] (perceptually encoded via
/// [`encode_sky_byte`]), with [`VIS_BAKED`].
pub(crate) fn visibility_words(v: [f32; 6]) -> [u32; 2] {
    let b = v.map(encode_sky_byte);
    [
        b[0] | b[1] << 8 | b[2] << 16 | b[3] << 24,
        b[4] | b[5] << 8 | VIS_BAKED,
    ]
}

/// Packs one face's normalized chromatic sky tint in `[0, 1]^3` into 10-bit `R3G4B3` (ADR-0131).
pub(crate) fn pack_tint_face(c: [f32; 3]) -> u32 {
    let r = (c[0].clamp(0.0, 1.0) * 7.0).round() as u32;
    let g = (c[1].clamp(0.0, 1.0) * 15.0).round() as u32;
    let b = (c[2].clamp(0.0, 1.0) * 7.0).round() as u32;
    (r & 7) | ((g & 15) << 3) | ((b & 7) << 7)
}

/// Unpacks a 10-bit `R3G4B3` chromatic sky tint back into `[0, 1]^3` (ADR-0131).
pub(crate) fn unpack_tint_face(p: u32) -> [f32; 3] {
    [
        (p & 7) as f32 / 7.0,
        ((p >> 3) & 15) as f32 / 15.0,
        ((p >> 7) & 7) as f32 / 7.0,
    ]
}

/// Packs six faces' chromatic sky tints into `TINT_WORD` (`r[9..11]`, ADR-0131). Returns `[0, 0]`
/// (with [`SKY_TINT_BAKED`] clear) when all six faces quantize to neutral `(1, 1, 1)`.
pub(crate) fn tint_words(tints: [[f32; 3]; 6]) -> [u32; 2] {
    let p = tints.map(pack_tint_face);
    if p.iter().all(|&q| q == TINT_NEUTRAL) {
        return [0, 0];
    }
    [
        p[0] | (p[1] << 10) | (p[2] << 20),
        p[3] | (p[4] << 10) | (p[5] << 20) | SKY_TINT_BAKED,
    ]
}

/// Whether record `r` carries a baked non-neutral chromatic sky tint (`SKY_TINT_BAKED`).
pub fn record_sky_tint_baked(r: &[u32]) -> bool {
    r[TINT_WORD + 1] & SKY_TINT_BAKED != 0
}

/// Direction `face`'s chromatic sky tint in `[0, 1]^3` of record `r` (ADR-0131): `[1.0; 3]` when
/// `SKY_TINT_BAKED` is clear (unglazed cells).
pub fn record_sky_tint(r: &[u32], face: usize) -> [f32; 3] {
    if !record_sky_tint_baked(r) {
        return [1.0; 3];
    }
    let w = r[TINT_WORD + face / 3];
    unpack_tint_face((w >> (10 * (face % 3))) & 0x3FF)
}

/// The store header's flags word: bit 1 ([`FLAG_CELL4`]) where the records' cells are 4 voxels.
pub(crate) const STORE_FLAGS: u64 = 12;

/// The brick records hold eight cells of 4 voxels.
pub(crate) const FLAG_CELL4: u32 = 2;

/// The brick level's cell by default, in voxels: the brick.
pub const BRICK_CELL: u32 = 8;

/// Words of a brick's record of cells of `cell` voxels: [`BRICK_WORDS`] a cell.
pub(crate) fn record_words(cell: u32) -> usize {
    BRICK_WORDS * (8 / cell).pow(3) as usize
}

/// A block's word holding its light summary (ADR-0053): one record in the cell record's format,
/// just past the directory, so the chunk table's word reaches it with no second read.
pub const SUMMARY_AT: u64 = DIRECTORY_WORDS;

/// A block's word holding the shader frame its list was applied in plus one where the light
/// pass runs its landing fade (ADR-0108), 0 for none: stamped by the render half at apply
/// (`Lists::apply`), never by the bake half, whose copy takes it from the report.
pub const FADE_AT: u64 = SUMMARY_AT + BRICK_WORDS as u64;

/// A block's word holding its fade's shape: the frames in bits 0 to 4 ([`FADE`] or
/// [`DIG_FADE`]) and `FADE_VIS`; 0 where the block was placed with no fade.
pub const FADE_SHAPE: u64 = FADE_AT + 1;

/// [`FADE_SHAPE`]'s bit: the sky visibilities ride the fade (a dig's held record).
pub(crate) const FADE_VIS: u32 = 1 << 5;

/// A block's word holding the first word of the block it fades from, of the same layout, kept
/// in the pool until the fade's last frame; 0 for none.
pub const FADE_FROM: u64 = FADE_SHAPE + 1;

/// A block's [`BRICK_WORDS`] words for the missing-light chain's record a first block fades
/// from (ADR-0108), read where the block's shape holds frames and [`FADE_FROM`] is 0.
pub const FADE_CHAIN: u64 = FADE_FROM + 1;

/// A block's words before its first brick record: the directory, the summary and the fade
/// words.
pub(crate) const BLOCK_HEAD_WORDS: u64 = FADE_CHAIN + BRICK_WORDS as u64;

/// The weight of the target at shader frame `frame` in a fade stamped `at` ([`FADE_AT`]) of
/// shape `shape` ([`FADE_SHAPE`]): `(d + 1) / frames` with `d` the frames since the stamp's
/// frame, in wrapping `u32`; `None` outside the fade's frames (no stamp, the target shown from
/// frame `frames - 1` on, a frame behind the stamp). `hitrec.wgsl`'s `store_fade_weight` is
/// the same test.
pub fn fade_weight(at: u32, shape: u32, frame: u32) -> Option<f32> {
    let frames = shape & 31;
    let d = frame.wrapping_sub(at.wrapping_sub(1));
    (at != 0 && frames != 0 && d < frames - 1).then(|| (d + 1) as f32 / frames as f32)
}

/// The weight a fade stamped `at` of shape `shape` stood at in the frame before a block
/// stamped `new` landed on it, which is what that block fades from (a second link, ADR-0108):
/// `(new - at) / frames`, 0 for one frame's two stamps; `None` where the fade had ended or
/// there is none. `store_read.wgsl`'s `store_link_weight` is the same test.
pub(crate) fn link_weight(at: u32, shape: u32, new: u32) -> Option<f32> {
    let frames = shape & 31;
    let d = new.wrapping_sub(at);
    (at != 0 && d < frames).then(|| d as f32 / frames as f32)
}

/// What the light pass reads of a cell record: its six direction values, its six sky visibility
/// bytes (unrounded) and its six chromatic sky tints (`[1.0; 3]` when unglazed).
#[cfg(test)]
pub(crate) type ShaderRead = ([[f32; 3]; 6], [f32; 6], [[f32; 3]; 6]);

/// A cell record's own words as the light pass reads them outside a fade.
#[cfg(test)]
pub(crate) fn shader_plain(r: &[u32]) -> ShaderRead {
    let byte = |f: usize| ((r[VIS_WORD + f / 4] >> (8 * (f % 4))) & 255) as f32;
    (
        std::array::from_fn(|f| rgb9e5_unpack(r[f])),
        std::array::from_fn(byte),
        std::array::from_fn(|f| record_sky_tint(r, f)),
    )
}

/// What the light pass reads of the cell record `to` of a block whose fade stands at weight
/// `t` ([`fade_weight`]) over the same record `from` of the block it fades from, under `vis`
/// ([`FADE_VIS`]): the six direction values (`store_read.wgsl`'s `store_rgb`), the six sky
/// visibilities in bytes unrounded (`store_byte`), and the six chromatic sky tints
/// (`store_sky_tint`). The same flag tests as `fade_mix`: the sky bytes and tints mix under
/// `vis` where both hold [`VIS_BAKED`] and neither is [`SKY_STALE`]; else they are `to`'s.
#[cfg(test)]
pub(crate) fn shader_mix(from: &[u32], to: &[u32], t: f32, vis: bool) -> ShaderRead {
    shader_mix_over(shader_plain(from), from, to, t, vis)
}

/// [`shader_mix`] where the from record `from` reads `shown` (its own fade, stopped at the
/// weight [`link_weight`] gives: the second link); `from`'s flags decide what mixes.
#[cfg(test)]
pub(crate) fn shader_mix_over(
    shown: ShaderRead,
    from: &[u32],
    to: &[u32],
    t: f32,
    vis: bool,
) -> ShaderRead {
    let mix = |a: f32, b: f32| a * (1.0 - t) + b * t;
    let own = shader_plain(to);
    let rgb = std::array::from_fn(|f| [0, 1, 2].map(|k| mix(shown.0[f][k], own.0[f][k])));
    let mixable = |w: u32| w & VIS_BAKED != 0 && w & SKY_STALE == 0;
    let sky = vis && mixable(from[VIS_WORD + 1]) && mixable(to[VIS_WORD + 1]);
    let bytes = std::array::from_fn(|f| {
        let b = own.1[f];
        if sky { mix(shown.1[f], b) } else { b }
    });
    let tints = std::array::from_fn(|f| {
        let b = own.2[f];
        if sky {
            [0, 1, 2].map(|k| mix(shown.2[f][k], b[k]))
        } else {
            b
        }
    });
    (rgb, bytes, tints)
}

/// The flags word's bits 2 and 3: the missing-light mode ([`MissingLight::bits`]).
pub(crate) const FLAG_MISSING_SHIFT: u32 = 2;

/// A brick's record from its faces' states, one [`BRICK_WORDS`] record a cell of `cell` voxels in
/// cell order: each direction the mean of the cell's baked faces' values, the mask of the
/// directions it has, and the material of the sample that read the largest luminance over the
/// cell; under `sky` each direction's peak sky transmittance `m_f = max(r, g, b)` in `VIS_WORD`
/// and (when any face is non-neutral) normalized `R3G4B3` chromaticities `T_sky / m_f` in
/// `TINT_WORD` with `SKY_TINT_BAKED` (ADR-0131).
pub(super) fn brick_record(
    states: &[FaceState],
    clamp: bool,
    cell: u32,
    sky: bool,
    tier: u8,
) -> Vec<u32> {
    let side = (8 / cell) as usize;
    let cells = side * side * side;
    let mut sums = vec![[[0f64; 3]; 6]; cells];
    let mut counts = vec![[0u32; 6]; cells];
    let mut best = vec![(-1f32, 0u16); cells];
    let mut vis = vec![[([0f64; 3], 0u32); 6]; cells];
    for s in states {
        let l = s.voxel.map(|x| (x.rem_euclid(8) as u32 / cell) as usize);
        let c = l[0] + side * (l[1] + side * l[2]);
        let f = usize::from(s.face);
        if s.n == 0 {
            continue;
        }
        if s.best > best[c].0 {
            best[c] = (s.best, s.material);
        }
        let v = s.mean(s.kept(clamp));
        for k in 0..3 {
            sums[c][f][k] += f64::from(v[k]);
        }
        counts[c][f] += 1;
        if let Some(rgb) = s.sky_rgb() {
            for (acc, x) in vis[c][f].0.iter_mut().zip(rgb) {
                *acc += x;
            }
            vis[c][f].1 += 1;
        }
    }
    let mut out = vec![0u32; BRICK_WORDS * cells];
    for c in 0..cells {
        let r = &mut out[BRICK_WORDS * c..BRICK_WORDS * (c + 1)];
        let mut mask = 0u32;
        for f in 0..6 {
            if counts[c][f] > 0 {
                let n = f64::from(counts[c][f]);
                r[f] = rgb9e5_pack(sums[c][f].map(|x| (x / n) as f32));
                mask |= 1 << f;
            }
        }
        r[6] = u32::from(best[c].1) | mask << 16;
        if sky {
            let mut peaks = [0.0f32; 6];
            let mut tints = [[1.0f32; 3]; 6];
            for f in 0..6 {
                let (sum, n) = vis[c][f];
                if n > 0 {
                    let mean = sum.map(|x| (x / f64::from(n)) as f32);
                    let m = mean[0].max(mean[1]).max(mean[2]);
                    peaks[f] = m;
                    if m > 0.0 {
                        tints[f] = mean.map(|x| (x / m).clamp(0.0, 1.0));
                    }
                }
            }
            r[VIS_WORD..VIS_WORD + 2].copy_from_slice(&visibility_words(peaks));
            r[TINT_WORD..TINT_WORD + 2].copy_from_slice(&tint_words(tints));
        }
        r[VIS_WORD + 1] |= u32::from(tier) << TIER_SHIFT;
    }
    out
}

struct SmoothGrid<'a> {
    grid: usize,
    sigma_y: f32,
    cell_idx: &'a [u32],
    vals: &'a [[f32; 6]],
    masks: &'a [u8],
}

struct SmoothRgbGrid<'a> {
    grid: usize,
    sigma_y: f32,
    cell_idx: &'a [u32],
    vals: &'a [[[f32; 3]; 6]],
    masks: &'a [u8],
}

/// Variance-stabilized scalar sky intensity `sqrt((r + g + b) / 3)` used for bilateral
/// edge-stopping weights on glazed chunks: invariant across equal-energy hue splits (red vs blue
/// rays hitting the same stained-glass mosaic) while preserving sharp doorway/shadow edges.
fn sky_intensity_sqrt(c: [f32; 3]) -> f32 {
    ((c[0] + c[1] + c[2]) / 3.0).max(0.0).sqrt()
}

/// Bilateral 3x3x3 smooth for one cell's six sky visibilities in `sqrt(v)` space (coplanar and
/// 1-cell diagonally stepped vault/arch neighbors; skips directly stacked parallel walls).
fn smooth_sky_cell(g: &SmoothGrid<'_>, c: [usize; 3], mask: u8, yc_all: [f32; 6]) -> [f32; 6] {
    let flat = |p: [usize; 3]| p[0] + g.grid * (p[1] + g.grid * p[2]);
    let mut out = yc_all;
    for (f, out_y) in out.iter_mut().enumerate() {
        if (mask >> f) & 1 == 0 {
            continue;
        }
        let yc = yc_all[f];
        let axis = f / 2;
        let ta = (axis + 1) % 3;
        let tb = (axis + 2) % 3;
        let mut sum = 0.0f32;
        let mut w_sum = 0.0f32;
        for dn in -1i32..=1 {
            for db in -1i32..=1 {
                for da in -1i32..=1 {
                    let manh = da.abs() + db.abs();
                    if dn != 0 && manh == 0 {
                        continue;
                    }
                    let mut nc = [c[0] as i32, c[1] as i32, c[2] as i32];
                    nc[axis] += dn;
                    nc[ta] += da;
                    nc[tb] += db;
                    if nc.iter().any(|&v| v < 0 || v >= g.grid as i32) {
                        continue;
                    }
                    let nid = g.cell_idx[flat([nc[0] as usize, nc[1] as usize, nc[2] as usize])];
                    if nid == u32::MAX || (g.masks[nid as usize] >> f) & 1 == 0 {
                        continue;
                    }
                    let yn = g.vals[nid as usize][f];
                    let spatial = match (dn == 0, manh) {
                        (true, 0) => 1.0f32,
                        (true, 1) => 0.7,
                        (true, _) => 0.45,
                        (false, 1) => 0.35,
                        (false, _) => 0.2,
                    };
                    let diff = (yn - yc) / g.sigma_y;
                    let w = spatial * (-diff * diff).exp();
                    sum += w * yn;
                    w_sum += w;
                }
            }
        }
        *out_y = if w_sum > 0.0 { sum / w_sum } else { yc };
    }
    out
}

/// Intensity-guided bilateral 3x3x3 smooth for one glazed cell's six linear RGB sky
/// transmittances (`peak * tint`): averages linear RGB to conserve energy across hue mixtures
/// while gating weights by `sky_intensity_sqrt` so stained-glass mosaic noise smooths out
/// without blurring sharp doorway or shadow edges (ADR-0131).
fn smooth_sky_cell_rgb(
    g: &SmoothRgbGrid<'_>,
    c: [usize; 3],
    mask: u8,
    rgb_all: [[f32; 3]; 6],
) -> [[f32; 3]; 6] {
    let flat = |p: [usize; 3]| p[0] + g.grid * (p[1] + g.grid * p[2]);
    let mut out = rgb_all;
    for (f, out_rgb) in out.iter_mut().enumerate() {
        if (mask >> f) & 1 == 0 {
            continue;
        }
        let rgb_c = rgb_all[f];
        let yc = sky_intensity_sqrt(rgb_c);
        let axis = f / 2;
        let ta = (axis + 1) % 3;
        let tb = (axis + 2) % 3;
        let mut sum = [0.0f32; 3];
        let mut w_sum = 0.0f32;
        for dn in -1i32..=1 {
            for db in -1i32..=1 {
                for da in -1i32..=1 {
                    let manh = da.abs() + db.abs();
                    if dn != 0 && manh == 0 {
                        continue;
                    }
                    let mut nc = [c[0] as i32, c[1] as i32, c[2] as i32];
                    nc[axis] += dn;
                    nc[ta] += da;
                    nc[tb] += db;
                    if nc.iter().any(|&v| v < 0 || v >= g.grid as i32) {
                        continue;
                    }
                    let nid = g.cell_idx[flat([nc[0] as usize, nc[1] as usize, nc[2] as usize])];
                    if nid == u32::MAX || (g.masks[nid as usize] >> f) & 1 == 0 {
                        continue;
                    }
                    let rgb_n = g.vals[nid as usize][f];
                    let yn = sky_intensity_sqrt(rgb_n);
                    let spatial = match (dn == 0, manh) {
                        (true, 0) => 1.0f32,
                        (true, 1) => 0.85,
                        (true, _) => 0.65,
                        (false, 1) => 0.40,
                        (false, _) => 0.25,
                    };
                    let diff = (yn - yc) / g.sigma_y;
                    let w = spatial * (-diff * diff).exp();
                    for k in 0..3 {
                        sum[k] += w * rgb_n[k];
                    }
                    w_sum += w;
                }
            }
        }
        *out_rgb = if w_sum > 0.0 {
            sum.map(|s| s / w_sum)
        } else {
            rgb_c
        };
    }
    out
}

/// Holds indexed baked-sky cells for one chunk block during [`smooth_block_sky`].
struct SmoothIndex {
    grid: usize,
    cell_idx: Vec<u32>,
    masks: Vec<u8>,
    offs: Vec<usize>,
    coords: Vec<[usize; 3]>,
    editable: Vec<usize>,
    any_tinted: bool,
}

fn smooth_block_sky_scalar(block: &mut [u32], idx: &SmoothIndex, coarse_or_far: bool) {
    // Unglazed chunk fast path: exact scalar `sqrt(v)` bilateral smooth so unglazed outdoor
    // and cave chunks stay bit-identical with `SKY_TINT_BAKED == 0`.
    let n_eff = if coarse_or_far { 24.0f32 } else { 64.0f32 };
    let sigma_y = if coarse_or_far {
        0.24f32
    } else {
        (2.4 / (2.0 * n_eff.sqrt())).max(0.14)
    };
    let mut vals: Vec<[f32; 6]> = idx
        .offs
        .iter()
        .zip(&idx.masks)
        .map(|(&off, &mask)| {
            let rec = &block[off..off + BRICK_WORDS];
            std::array::from_fn(|f| {
                if (mask >> f) & 1 != 0 {
                    ((rec[VIS_WORD + f / 4] >> (8 * (f % 4))) & 255) as f32 / 255.0
                } else {
                    0.0
                }
            })
        })
        .collect();
    let mut next = vals.clone();
    for _ in 0..2 {
        let sg = SmoothGrid {
            grid: idx.grid,
            sigma_y,
            cell_idx: &idx.cell_idx,
            vals: &vals,
            masks: &idx.masks,
        };
        for &id in &idx.editable {
            next[id] = smooth_sky_cell(&sg, idx.coords[id], idx.masks[id], vals[id]);
        }
        std::mem::swap(&mut vals, &mut next);
    }
    for &id in &idx.editable {
        let off = idx.offs[id];
        let flags = block[off + VIS_WORD + 1] & !0xFFFF;
        let b = vals[id].map(|y| (y.clamp(0.0, 1.0) * 255.0).round() as u32);
        block[off + VIS_WORD] = b[0] | b[1] << 8 | b[2] << 16 | b[3] << 24;
        block[off + VIS_WORD + 1] = b[4] | b[5] << 8 | flags;
    }
}

fn smooth_block_sky_rgb(block: &mut [u32], idx: &SmoothIndex, coarse_or_far: bool) {
    let sigma_y = if coarse_or_far { 0.28f32 } else { 0.22f32 };
    let passes = if coarse_or_far { 5 } else { 4 };
    let mut vals: Vec<[[f32; 3]; 6]> = idx
        .offs
        .iter()
        .zip(&idx.masks)
        .map(|(&off, &mask)| {
            let rec = &block[off..off + BRICK_WORDS];
            std::array::from_fn(|f| {
                if (mask >> f) & 1 != 0 {
                    let peak = decode_sky_byte(rec[VIS_WORD + f / 4] >> (8 * (f % 4)));
                    let tint = record_sky_tint(rec, f);
                    [peak * tint[0], peak * tint[1], peak * tint[2]]
                } else {
                    [0.0; 3]
                }
            })
        })
        .collect();
    let mut next = vals.clone();
    for _ in 0..passes {
        let sg = SmoothRgbGrid {
            grid: idx.grid,
            sigma_y,
            cell_idx: &idx.cell_idx,
            vals: &vals,
            masks: &idx.masks,
        };
        for &id in &idx.editable {
            next[id] = smooth_sky_cell_rgb(&sg, idx.coords[id], idx.masks[id], vals[id]);
        }
        std::mem::swap(&mut vals, &mut next);
    }
    for &id in &idx.editable {
        let off = idx.offs[id];
        let mask = idx.masks[id];
        let flags = block[off + VIS_WORD + 1] & !0xFFFF;
        let mut peaks = [0.0f32; 6];
        let mut tints = [[1.0f32; 3]; 6];
        for f in 0..6 {
            if (mask >> f) & 1 == 0 {
                continue;
            }
            let rgb = vals[id][f];
            let peak = rgb[0].max(rgb[1]).max(rgb[2]).clamp(0.0, 1.0);
            peaks[f] = peak;
            if peak > 0.0 {
                tints[f] = rgb.map(|x| (x / peak).clamp(0.0, 1.0));
            }
        }
        let b = peaks.map(encode_sky_byte);
        block[off + VIS_WORD] = b[0] | b[1] << 8 | b[2] << 16 | b[3] << 24;
        block[off + VIS_WORD + 1] = b[4] | b[5] << 8 | flags;
        let tw = tint_words(tints);
        block[off + TINT_WORD] = tw[0];
        block[off + TINT_WORD + 1] = tw[1];
    }
}

/// Edge-preserving 3D bilateral smooth of newly baked sky visibilities (and chromatic tints on
/// glazed chunks, ADR-0131) within one chunk block (Plan 0155 Phases 4 & 4b, Plan 0176):
/// - Unglazed chunks (`SKY_TINT_BAKED == 0` on every cell) run the exact 2-pass scalar `sqrt(v)`
///   bilateral filter and leave `TINT_WORD == [0, 0]` bit-identical.
/// - Glazed chunks (any cell carrying `SKY_TINT_BAKED`) smooth full 3-channel linear RGB sky
///   transmittance `peak * tint` with intensity-guided bilateral weights in `sqrt((r+g+b)/3)`
///   space across 4 passes (5 on coarse/far) and re-factor each cell back into `(VIS_WORD,
///   TINT_WORD)`, eliminating single-brick rainbow polka-dots and dark interior holes while
///   preserving sharp doorway edges.
pub(super) fn smooth_block_sky(
    block: &mut [u32],
    cell: u32,
    bricks: &[(u16, Vec<u16>)],
    kept_bricks: &std::collections::HashMap<u16, Vec<u32>>,
    coarse_or_far: bool,
) {
    let side = (8 / cell.max(1)) as usize;
    let grid = 8 * side;
    let cells = side * side * side;
    let rec_offset = |blk: &[u32], c: [usize; 3]| -> Option<usize> {
        let b = [c[0] / side, c[1] / side, c[2] / side];
        let dir = blk[b[0] + 8 * (b[1] + 8 * b[2])];
        if dir == 0 {
            return None;
        }
        let run = (dir >> 11) as usize;
        let l = [c[0] % side, c[1] % side, c[2] % side];
        Some(run - BRICK_WORDS * cells + BRICK_WORDS * (l[0] + side * (l[1] + side * l[2])))
    };
    let mut idx = SmoothIndex {
        grid,
        cell_idx: vec![u32::MAX; grid * grid * grid],
        masks: Vec::new(),
        offs: Vec::new(),
        coords: Vec::new(),
        editable: Vec::new(),
        any_tinted: false,
    };
    let flat = |c: [usize; 3]| c[0] + grid * (c[1] + grid * c[2]);
    for slot in 0..CHUNK_BRICKS {
        if block[slot] == 0 {
            continue;
        }
        let b = [slot % 8, (slot / 8) % 8, slot / 64];
        for lz in 0..side {
            for ly in 0..side {
                for lx in 0..side {
                    let c = [b[0] * side + lx, b[1] * side + ly, b[2] * side + lz];
                    let Some(off) = rec_offset(block, c) else {
                        continue;
                    };
                    let rec = &block[off..off + BRICK_WORDS];
                    if rec[VIS_WORD + 1] & VIS_BAKED == 0 || record_sky_stale(rec) {
                        continue;
                    }
                    let mask = ((rec[6] >> 16) & 63) as u8;
                    if mask == 0 {
                        continue;
                    }
                    if record_sky_tint_baked(rec) {
                        idx.any_tinted = true;
                    }
                    let id = idx.offs.len();
                    idx.cell_idx[flat(c)] = id as u32;
                    idx.masks.push(mask);
                    idx.offs.push(off);
                    idx.coords.push(c);
                }
            }
        }
    }
    for &(slot, _) in bricks {
        if kept_bricks.contains_key(&slot) {
            continue;
        }
        let s = usize::from(slot);
        let b = [s % 8, (s / 8) % 8, s / 64];
        for lz in 0..side {
            for ly in 0..side {
                for lx in 0..side {
                    let id =
                        idx.cell_idx[flat([b[0] * side + lx, b[1] * side + ly, b[2] * side + lz])];
                    if id != u32::MAX {
                        idx.editable.push(id as usize);
                    }
                }
            }
        }
    }
    if idx.editable.is_empty() {
        return;
    }
    if idx.any_tinted {
        smooth_block_sky_rgb(block, &idx, coarse_or_far);
    } else {
        smooth_block_sky_scalar(block, &idx, coarse_or_far);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb9e5_holds_a_value_within_its_step() {
        for c in [
            [1.0f32, 0.5, 0.25],
            [0.003, 0.002, 0.001],
            [1234.5, 3.0, 800.0],
            [1e-6, 0.0, 0.0],
        ] {
            let d = rgb9e5_unpack(rgb9e5_pack(c));
            let top = c[0].max(c[1]).max(c[2]);
            for k in 0..3 {
                // Half a step: a 9-bit mantissa, over the format's floor of 2^-24.
                let half_step = (top / 256.0).max(2f32.powi(-25));
                assert!((d[k] - c[k]).abs() <= half_step, "{c:?} read {d:?}");
            }
        }
        assert_eq!(rgb9e5_pack([0.0; 3]), 0);
        assert_eq!(rgb9e5_unpack(0), [0.0; 3]);
    }

    #[test]
    fn the_visibility_words_round_trip_by_direction() {
        let mut r = [0u32; BRICK_WORDS];
        r[6] = 0b11_1111 << 16;
        let v = [0.0, 0.001, 0.004, 0.25, 0.75, 1.0];
        r[VIS_WORD..VIS_WORD + 2].copy_from_slice(&visibility_words(v));
        for (f, x) in v.iter().enumerate() {
            let got = record_visibility(&r, f).expect("baked with a sky");
            let max_err = (x.sqrt() / 255.0) + 1.0 / (255.0 * 255.0) + 1e-6;
            assert!((got - x).abs() <= max_err, "{f}: {got} {x}");
        }
        // Dark-interior visibilities below 1/255 stay distinct and nonzero under perceptual
        // `sqrt` encoding (no binary 0/1 cliff).
        assert!(record_visibility(&r, 1).unwrap() > 0.0005);
        assert!(record_visibility(&r, 2).unwrap() > record_visibility(&r, 1).unwrap() * 2.0);
        r[6] = 1 << 16;
        assert_eq!(
            record_visibility(&r, 1),
            None,
            "the mask lacks the direction"
        );
        assert_eq!(
            record_visibility(&[0; BRICK_WORDS], 0),
            None,
            "no sky baked"
        );
    }

    /// Plan 0176 Phase 3 (ADR-0131): 6-face `R3G4B3` chromatic sky tints round-trip in `TINT_WORD`
    /// (`r[9..11]`) while keeping `BRICK_WORDS == 11`, neutral cells leave `SKY_TINT_BAKED == 0`
    /// and zero words, `DIG_HELD` bits `20..25` in `r[VIS_WORD + 1]` coexist with `VIS_BAKED`,
    /// `SKY_STALE` and `TIER_SHIFT`, and `ADR-0108` fades interpolate chromatic tints cleanly.
    #[test]
    fn tint_words_dig_held_and_fades_round_trip() {
        assert_eq!(BRICK_WORDS, 11);
        assert_eq!(TINT_WORD, 9);
        assert_eq!(DIG_HELD_SHIFT, 20);

        // 1. All 6 faces' R3G4B3 chromaticities round-trip within half a quantization step.
        let tints = [
            [1.0f32, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.14, 0.27, 1.0],
            [1.0, 0.53, 0.29],
            [0.57, 0.20, 0.86],
            [1.0, 1.0, 1.0],
        ];
        let mut r = [0u32; BRICK_WORDS];
        r[6] = 0b11_1111 << 16;
        r[VIS_WORD..VIS_WORD + 2].copy_from_slice(&visibility_words([0.5; 6]));
        r[TINT_WORD..TINT_WORD + 2].copy_from_slice(&tint_words(tints));
        assert!(record_sky_tint_baked(&r));
        assert_eq!(r[TINT_WORD] >> 30, 0, "word 9 top 2 bits unused");
        assert_eq!((r[TINT_WORD + 1] >> 30) & 1, 0, "word 10 bit 30 unused");
        for (f, want) in tints.iter().enumerate() {
            let got = record_sky_tint(&r, f);
            assert!((got[0] - want[0]).abs() <= 0.5 / 7.0 + 1e-6, "f={f} r");
            assert!((got[1] - want[1]).abs() <= 0.5 / 15.0 + 1e-6, "f={f} g");
            assert!((got[2] - want[2]).abs() <= 0.5 / 7.0 + 1e-6, "f={f} b");
        }

        // 2. Neutral unglazed record writes [0, 0] with SKY_TINT_BAKED == 0 and reads [1, 1, 1].
        let neutral = tint_words([[1.0; 3]; 6]);
        assert_eq!(neutral, [0, 0]);
        let mut unglazed = [0u32; BRICK_WORDS];
        unglazed[TINT_WORD..TINT_WORD + 2].copy_from_slice(&neutral);
        assert!(!record_sky_tint_baked(&unglazed));
        for f in 0..6 {
            assert_eq!(record_sky_tint(&unglazed, f), [1.0; 3]);
        }

        // 3. DIG_HELD bits 20..25 coexist with VIS_BAKED, SKY_STALE and TIER_SHIFT without clobber.
        let mut held = [0u32; BRICK_WORDS];
        held[6] = 0b00_0001 << 16; // face 0 present, faces 1..5 absent
        held[VIS_WORD..VIS_WORD + 2]
            .copy_from_slice(&visibility_words([0.8, 0.25, 0.5, 0.0, 0.75, 0.36]));
        held[VIS_WORD + 1] |= SKY_STALE | (u32::from(TIER_FAR) << TIER_SHIFT);
        for f in [1usize, 4, 5] {
            held[VIS_WORD + 1] |= 1 << (DIG_HELD_SHIFT + f as u32);
        }
        assert_ne!(held[VIS_WORD + 1] & VIS_BAKED, 0);
        assert!(record_sky_stale(&held));
        assert_eq!(record_tier(&held), TIER_FAR);
        assert_eq!(
            (held[VIS_WORD + 1] & DIG_HELD) >> DIG_HELD_SHIFT,
            (1 << 1) | (1 << 4) | (1 << 5)
        );
        assert!(record_visibility(&held, 0).is_some());
        assert_eq!(record_visibility(&held, 1), None);
        assert!((record_dig_visibility(&held, 1).expect("dig held face 1") - 0.25).abs() < 0.01);
        assert_eq!(record_dig_visibility(&held, 2), None, "unmarked face 2");
        assert!((record_dig_visibility(&held, 4).expect("dig held face 4") - 0.75).abs() < 0.01);
        assert!((record_dig_visibility(&held, 5).expect("dig held face 5") - 0.36).abs() < 0.01);

        // 4. ADR-0108 fade mixes sky tints between unglazed neutral and glazed cobalt.
        let mut from = [0u32; BRICK_WORDS];
        from[6] = 0b11_1111 << 16;
        from[VIS_WORD..VIS_WORD + 2].copy_from_slice(&visibility_words([0.25; 6]));
        let mut to = from;
        let cobalt = [0.0f32, 0.2, 1.0];
        to[TINT_WORD..TINT_WORD + 2].copy_from_slice(&tint_words([cobalt; 6]));
        let (_, _, mixed) = shader_mix(&from, &to, 0.5, true);
        let q_cobalt = record_sky_tint(&to, 0);
        for (f, row) in mixed.iter().enumerate() {
            for (k, &got) in row.iter().enumerate() {
                let want = 0.5 * (1.0 + q_cobalt[k]);
                assert!(
                    (got - want).abs() < 1e-6,
                    "fade t=0.5 face {f} ch {k}: {got} vs {want}",
                );
            }
        }
        // Without FADE_VIS or when SKY_STALE, tint stays at target.
        let (_, _, no_vis) = shader_mix(&from, &to, 0.5, false);
        assert_eq!(no_vis[0], q_cobalt);
        from[VIS_WORD + 1] |= SKY_STALE;
        let (_, _, stale) = shader_mix(&from, &to, 0.5, true);
        assert_eq!(stale[0], q_cobalt);
    }

    /// A packed direction is never 0 and comes back within 1e-3 of itself, below the horizon too.
    #[test]
    fn a_packed_direction_round_trips() {
        for d in [
            [0.0f32, 0.0, 1.0],
            [0.0, 0.0, -1.0],
            [0.6, -0.48, 0.64],
            [-0.36, 0.48, -0.8],
            [1.0, 0.0, 0.0],
        ] {
            let w = pack_direction(d);
            assert_ne!(w, 0, "{d:?}");
            let got = unpack_direction(w).expect("a direction");
            for k in 0..3 {
                assert!((got[k] - d[k]).abs() < 1e-3, "{d:?} read {got:?}");
            }
        }
        assert_eq!(unpack_direction(0), None);
        assert_eq!(pack_direction([0.0; 3]), 0);
    }

    #[test]
    fn the_standard_error_reads_zero_for_a_constant_and_falls_with_the_count() {
        assert_eq!(se_levels(1024, 0.0, 0.0), 0.0);
        let constant = se_levels(1024, 1024.0 * 0.01, 1024.0 * 0.0001);
        assert!(constant.abs() < 1e-3, "{constant}");
        let at = |n: u64| se_levels(n, n as f64 * 0.01, n as f64 * 0.0002);
        assert!(at(4096) < at(1024) * 0.51, "{} {}", at(4096), at(1024));
    }

    #[test]
    fn smooth_block_sky_reduces_vault_variance_and_preserves_edges() {
        let mut block = vec![0u32; BLOCK_HEAD_WORDS as usize];
        let mut bricks = Vec::new();
        let mut push_brick = |bx: usize, by: usize, bz: usize, vis_neg_z: f32| {
            let slot = (bx + 8 * (by + 8 * bz)) as u16;
            let mut rec = [0u32; BRICK_WORDS];
            rec[6] = 1 << (16 + 5);
            rec[VIS_WORD..VIS_WORD + 2]
                .copy_from_slice(&visibility_words([0.0, 0.0, 0.0, 0.0, 0.0, vis_neg_z]));
            block.extend_from_slice(&rec);
            block[usize::from(slot)] = ((block.len() as u32) << 11) | 1;
            bricks.push((slot, vec![]));
        };
        // Diagonal stepped vault (low noisy visibility) plus a sharp sunlit doorway brick.
        for (i, v) in [0.08f32, 0.16, 0.09, 0.17].into_iter().enumerate() {
            push_brick(i, 2, i, v);
        }
        push_brick(4, 2, 3, 0.85);
        let kept = std::collections::HashMap::new();
        let before: Vec<f32> = (0..4)
            .map(|i| {
                let run = (block[i + 8 * (2 + 8 * i)] >> 11) as usize;
                record_visibility(&block[run - BRICK_WORDS..run], 5).unwrap()
            })
            .collect();
        let spread = |xs: &[f32]| {
            xs.iter().copied().fold(0.0f32, f32::max) - xs.iter().copied().fold(1.0f32, f32::min)
        };
        smooth_block_sky(&mut block, BRICK_CELL, &bricks, &kept, false);
        let after: Vec<f32> = (0..4)
            .map(|i| {
                let run = (block[i + 8 * (2 + 8 * i)] >> 11) as usize;
                record_visibility(&block[run - BRICK_WORDS..run], 5).unwrap()
            })
            .collect();
        let door_run = (block[4 + 8 * (2 + 8 * 3)] >> 11) as usize;
        let door = record_visibility(&block[door_run - BRICK_WORDS..door_run], 5).unwrap();
        assert!(
            spread(&after) < spread(&before) * 0.7,
            "diagonal vault spread should drop: before {before:?} after {after:?}"
        );
        assert!(
            door > 0.80,
            "sharp sunlit doorway jump should stay preserved: {door}"
        );
    }

    #[test]
    fn smooth_block_sky_lifts_dark_interior_zero_holes_without_blurring_doorway() {
        let mut block = vec![0u32; BLOCK_HEAD_WORDS as usize];
        let mut bricks = Vec::new();
        let mut push_brick = |bx: usize, by: usize, bz: usize, vis_neg_x: f32| {
            let slot = (bx + 8 * (by + 8 * bz)) as u16;
            let mut rec = [0u32; BRICK_WORDS];
            rec[6] = 1 << 16;
            rec[VIS_WORD..VIS_WORD + 2]
                .copy_from_slice(&visibility_words([vis_neg_x, 0.0, 0.0, 0.0, 0.0, 0.0]));
            block.extend_from_slice(&rec);
            block[usize::from(slot)] = ((block.len() as u32) << 11) | 1;
            bricks.push((slot, vec![]));
        };
        // 3x3 flat interior wall at bx = 4 with a 0.0 drop-out at the center surrounded by 0.003,
        // plus an adjacent sunlit doorway at by = 4, bz = 2 (0.85).
        for by in 1..=3 {
            for bz in 1..=3 {
                let v = if by == 2 && bz == 2 { 0.0 } else { 0.003 };
                push_brick(4, by, bz, v);
            }
        }
        push_brick(4, 4, 2, 0.85);
        let kept = std::collections::HashMap::new();
        smooth_block_sky(&mut block, BRICK_CELL, &bricks, &kept, false);
        let center_run = (block[4 + 8 * (2 + 8 * 2)] >> 11) as usize;
        let center = record_visibility(&block[center_run - BRICK_WORDS..center_run], 0).unwrap();
        let door_run = (block[4 + 8 * (4 + 8 * 2)] >> 11) as usize;
        let door = record_visibility(&block[door_run - BRICK_WORDS..door_run], 0).unwrap();
        assert!(
            center > 0.001,
            "isolated 0.0 hole on dark flat interior wall must lift smoothly: {center}"
        );
        assert!(
            door > 0.80,
            "sharp sunlit doorway jump beside dark wall must stay preserved: {door}"
        );
        // Unglazed chunk must keep SKY_TINT_BAKED == 0 on every brick.
        for &(slot, _) in &bricks {
            let run = (block[usize::from(slot)] >> 11) as usize;
            let rec = &block[run - BRICK_WORDS..run];
            assert!(!record_sky_tint_baked(rec));
            assert_eq!(rec[TINT_WORD], 0);
            assert_eq!(rec[TINT_WORD + 1], 0);
        }
    }

    /// Plan 0176 Phase 4 fix: `smooth_block_sky` smooths 3-channel linear RGB sky transmittance on
    /// glazed chunks, eliminating alternating red/blue/0-hit single-brick polka-dots while
    /// preserving sharp sunlit doorway edges and leaving unglazed chunks at `SKY_TINT_BAKED == 0`.
    #[test]
    fn smooth_block_sky_smooths_chromatic_polka_dots_and_preserves_doorway() {
        let mut block = vec![0u32; BLOCK_HEAD_WORDS as usize];
        let mut bricks = Vec::new();
        let mut push_brick = |bx: usize, by: usize, bz: usize, peak: f32, tint: [f32; 3]| {
            let slot = (bx + 8 * (by + 8 * bz)) as u16;
            let mut rec = [0u32; BRICK_WORDS];
            rec[6] = 1 << 16;
            rec[VIS_WORD..VIS_WORD + 2]
                .copy_from_slice(&visibility_words([peak, 0.0, 0.0, 0.0, 0.0, 0.0]));
            let mut tints = [[1.0f32; 3]; 6];
            tints[0] = tint;
            rec[TINT_WORD..TINT_WORD + 2].copy_from_slice(&tint_words(tints));
            block.extend_from_slice(&rec);
            block[usize::from(slot)] = ((block.len() as u32) << 11) | 1;
            bricks.push((slot, vec![]));
        };
        // 5x5 flat glazed interior wall at bx = 4 with alternating 100%-saturated red and blue
        // polka-dots (`peak = 0.04`) and a 0-hit dark hole at the center (by=3, bz=3), plus an
        // adjacent bright neutral doorway at by = 6, bz = 3 (`peak = 0.85`).
        for by in 1..=5 {
            for bz in 1..=5 {
                let (peak, tint) = if by == 3 && bz == 3 {
                    (0.0, [1.0, 1.0, 1.0])
                } else if (by + bz) % 2 == 0 {
                    (0.04, [1.0, 0.0, 0.0])
                } else {
                    (0.04, [0.0, 0.0, 1.0])
                };
                push_brick(4, by, bz, peak, tint);
            }
        }
        push_brick(4, 6, 3, 0.85, [1.0, 1.0, 1.0]);
        let kept = std::collections::HashMap::new();
        smooth_block_sky(&mut block, BRICK_CELL, &bricks, &kept, false);

        // Interior bricks (2..=4 x 2..=4) must blend into smooth balanced violet (both R and B
        // strong, green near zero, no single-brick red/blue flips, no dark hole at center).
        let mut peaks = Vec::new();
        for by in 2..=4 {
            for bz in 2..=4 {
                let run = (block[4 + 8 * (by + 8 * bz)] >> 11) as usize;
                let rec = &block[run - BRICK_WORDS..run];
                let vis = record_visibility(rec, 0).unwrap();
                let tint = record_sky_tint(rec, 0);
                assert!(
                    record_sky_tint_baked(rec),
                    "glazed brick (4,{by},{bz}) should stay tinted"
                );
                assert!(
                    vis > 0.012,
                    "center/interior brick (4,{by},{bz}) must not stay dark: vis={vis}"
                );
                assert!(
                    tint[0] > 0.7 && tint[2] > 0.7 && tint[1] < 0.15,
                    "red+blue polka-dots at (4,{by},{bz}) should blend to smooth violet: {tint:?}"
                );
                peaks.push(vis);
            }
        }
        let max_v = peaks.iter().copied().fold(0.0f32, f32::max);
        let min_v = peaks.iter().copied().fold(1.0f32, f32::min);
        assert!(
            max_v / min_v < 1.35,
            "smoothed interior visibility must be uniform: min={min_v:.5} max={max_v:.5}"
        );

        // Sharp bright neutral doorway stays bright and neutral (no violet bleed).
        let door_run = (block[4 + 8 * (6 + 8 * 3)] >> 11) as usize;
        let door_rec = &block[door_run - BRICK_WORDS..door_run];
        let door_vis = record_visibility(door_rec, 0).unwrap();
        let door_tint = record_sky_tint(door_rec, 0);
        assert!(door_vis > 0.80, "doorway vis preserved: {door_vis}");
        assert!(
            !record_sky_tint_baked(door_rec) && door_tint == [1.0, 1.0, 1.0],
            "doorway must stay neutral (SKY_TINT_BAKED == 0): baked={} tint={door_tint:?}",
            record_sky_tint_baked(door_rec)
        );
    }
}
