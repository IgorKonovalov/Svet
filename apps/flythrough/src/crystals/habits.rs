//! Naica *Cueva de los Cristales* habit builders (pure integer math, zero floats):
//! - Dense radiating cauliflower / sea-urchin **rosettes** (`12–20` multi-length faceted blades
//!   erupting from rocky nucleation mounds, pairing ~40% whole glowing blades with ~60% whole
//!   transparent companion blades of the exact same hue).
//! - Chunky tabular **crust shelves** (`4–6` overlapping broad blades, 40–50% whole glowing and
//!   50–60% whole transparent of the same hue) encrusting mega-beam roots and overhangs.
//! - The spawn atrium **hero formation** (paired whole glowing + whole transparent crisscrossing
//!   mega-beams across all seven hues, dense basal cauliflower rosette beds, and an exposed dark
//!   fractured host-rock vault).

use svet_world::MaterialId;
use svet_world::hash::hash3;

use crate::cave::ROCK;
use crate::showcase::{AMETHYST, CITRINE, CRYSTAL, EMBER, JADE, ROSE, SAPPHIRE};

use super::prism::{FacetSpec, K, Prism, dominant_axis, norm_k, roll_cs, tangent_axes};

const HERO_SALT: u64 = 0xC275_7A10_0000_0006;

/// Builds a dense radiating cauliflower / sea-urchin rosette (`12..=20` tightly packed faceted
/// blades spanning `10..=38` voxels and `r = 2..=4`) erupting from a shared rocky nucleation
/// mound. Pairs ~40% whole glowing blades (`hue`) side-by-side with ~60% whole `TRANSLUCENT`
/// blades (`sheath_of(hue)`) of the exact same color across tall, medium and short blades.
pub(super) fn build_rosette(
    foot: [i64; 3],
    out_dir: [i64; 3],
    hue: MaterialId,
    seed: u64,
    key: [i32; 3],
    h: u64,
    out: &mut Vec<Prism>,
) {
    let (u, v) = tangent_axes(out_dir);
    // Rocky nucleation boss (`ROCK`) anchoring the radiating blades.
    let mound_a = [0, 1, 2].map(|k| foot[k] - out_dir[k] * 4);
    let mound_b = [0, 1, 2].map(|k| foot[k] + out_dir[k] * 5);
    out.push(Prism::new(
        mound_a,
        mound_b,
        FacetSpec::new(
            7 + (h % 3) as i64,
            1140,
            55,
            180,
            0,
            ((h >> 4) & 15) as usize,
        ),
        ROCK,
    ));

    let count = 12 + ((h >> 8) % 9) as i32; // 12..=20 blades per rosette
    for i in 0..count {
        let hi = hash3(seed, [key[0], key[1].wrapping_mul(32) + i, key[2]]);
        let (len, r_wide, spread_num): (i64, i64, i64) = if i < 4 {
            (24 + ((hi >> 4) % 15) as i64, 3 + (hi & 1) as i64, 540)
        } else if i < count - 5 {
            (15 + ((hi >> 4) % 12) as i64, 2 + (hi & 1) as i64, 1020)
        } else {
            (10 + ((hi >> 4) % 8) as i64, 2, 1620)
        };
        let (cs, sn) = roll_cs((i as usize) * 5 + ((hi >> 16) as usize));
        let radial = (spread_num * (640 + ((hi >> 24) % 460) as i64)) / K;
        let dir_k = norm_k(
            [0, 1, 2]
                .map(|k| out_dir[k] * K + u[k] * ((cs * radial) / K) + v[k] * ((sn * radial) / K)),
        );
        let (jit_u, jit_v) = (((hi >> 32) % 9) as i64 - 4, ((hi >> 36) % 9) as i64 - 4);
        let a = [0, 1, 2]
            .map(|k| foot[k] - out_dir[k] * 3 + u[k] * jit_u + v[k] * jit_v - (dir_k[k] * 2) / K);
        let b = [0, 1, 2].map(|k| a[k] + (dir_k[k] * len) / K);
        let roll = ((hi >> 12) & 15) as usize;
        let spec = if ((hi >> 44) & 1) == 0 {
            FacetSpec::new(
                r_wide,
                1420 + (((hi >> 46) % 420) as i64),
                80,
                420 + (((hi >> 54) % 160) as i64),
                (((hi >> 58) % 5) as i64 - 2) * 75,
                roll,
            )
        } else {
            FacetSpec::new(
                r_wide,
                1040 + (((hi >> 46) % 300) as i64),
                68 + (((hi >> 54) % 10) as i64),
                0,
                0,
                roll,
            )
        };
        // ~40% whole glowing blades and ~60% whole translucent companion blades of the exact
        // same hue interleaved across tall center, mid and short collar blades.
        if i % 5 == 0 || i % 5 == 2 {
            out.push(Prism::new(a, b, spec, hue));
        } else {
            out.push(Prism::translucent(a, b, spec, hue));
        }
    }
}

/// Builds a chunky tabular wall/ceiling overgrowth shelf (`4..=6` broad `r = 3..=6`,
/// `len = 10..=22` prisms) encrusting mega-beam roots and cavern overhangs, pairing 40–50% whole
/// glowing plates side-by-side with 50–60% whole `TRANSLUCENT` plates of the same `hue`.
pub(super) fn build_crust_shelf(
    foot: [i64; 3],
    out_dir: [i64; 3],
    hue: MaterialId,
    seed: u64,
    key: [i32; 3],
    h: u64,
    out: &mut Vec<Prism>,
) {
    let (u, v) = tangent_axes(out_dir);
    let count = 4 + ((h >> 4) % 3) as i32; // 4..=6 chunky overlapping blades
    for i in 0..count {
        let hi = hash3(seed, [key[0], key[1].wrapping_mul(16) + i, key[2]]);
        let len = 10 + ((hi >> 4) % 13) as i64;
        let r_wide = 3 + ((hi >> 12) % 4) as i64;
        let (off_u, off_v) = (((hi >> 16) % 17) as i64 - 8, ((hi >> 24) % 17) as i64 - 8);
        let (tu, tv) = (((hi >> 32) % 15) as i64 - 7, ((hi >> 40) % 15) as i64 - 7);
        let dir_k = norm_k([0, 1, 2].map(|k| out_dir[k] * 10 + u[k] * tu + v[k] * tv));
        let a = [0, 1, 2].map(|k| foot[k] - out_dir[k] * 4 + u[k] * off_u + v[k] * off_v);
        let b = [0, 1, 2].map(|k| a[k] + (dir_k[k] * len) / K);
        let spec = FacetSpec::new(
            r_wide,
            1380 + (((hi >> 48) % 480) as i64),
            82,
            380 + (((hi >> 56) % 180) as i64),
            (((hi >> 60) % 5) as i64 - 2) * 80,
            ((hi >> 8) & 15) as usize,
        );
        // 40–50% whole glowing plates alongside 50–60% whole translucent plates of the same hue.
        if i % 5 == 0 || i % 5 == 2 {
            out.push(Prism::new(a, b, spec, hue));
        } else {
            out.push(Prism::translucent(a, b, spec, hue));
        }
    }
}

/// Builds the Naica-inspired spawn atrium hero formation: seven paired crisscrossing mega-beam
/// clusters (each hue pairing a whole glowing girder side-by-side with a whole translucent twin
/// girder of the exact same hue), six dense basal cauliflower rosette beds and root crusts
/// across all seven hues, and an exposed dark fractured host-rock vault overhead on the
/// upper-right while keeping `--path crystals` 100% clear.
pub(super) fn build_hero_atrium(
    seed: u64,
    eye: [i64; 3],
    eye_clear: i64,
    floor_at: impl Fn(i32, i32) -> i64,
    ceiling_at: impl Fn(i32, i32, i32) -> i64,
) -> Vec<Prism> {
    let ceil_l = ceiling_at(100, 68, 52);
    let ceil_ros = ceiling_at(88, 58, 52);
    let f = |x, y, dz| [i64::from(x), i64::from(y), floor_at(x, y) + dz];

    // `(glowing_a, glowing_b, glowing_spec, glass_a, glass_b, glass_spec, hue)`
    type HeroPair = (
        [i64; 3],
        [i64; 3],
        FacetSpec,
        [i64; 3],
        [i64; 3],
        FacetSpec,
        MaterialId,
    );
    let hero_pairs: [HeroPair; 7] = [
        // Foreground-left to upper-center-back Naica selenite girder pair (`CRYSTAL`).
        (
            f(74, 78, -6),
            [130, 32, 70],
            FacetSpec::new(7, 1780, 84, 560, 140, 2),
            f(68, 70, -6),
            [118, 44, 60],
            FacetSpec::new(6, 1740, 84, 520, 100, 4),
            CRYSTAL,
        ),
        // Foreground sweeping right-to-left bridge (`SAPPHIRE`): glowing twin behind the
        // foreground translucent bridge so it directly back-lights its glass twin.
        (
            f(92, -16, -5),
            [124, 48, 22],
            FacetSpec::new(6, 1720, 84, 500, -100, 6),
            f(84, -14, -5),
            [116, 56, 26],
            FacetSpec::new(7, 1750, 84, 520, -120, 5),
            SAPPHIRE,
        ),
        // Left-ceiling plunging girder pair (`AMETHYST`).
        (
            [100, 68, ceil_l + 6],
            [128, 38, 12],
            FacetSpec::new(6, 1720, 84, 540, -160, 7),
            [92, 64, ceil_l + 6],
            [116, 46, 18],
            FacetSpec::new(6, 1680, 84, 500, -120, 9),
            AMETHYST,
        ),
        // Right-floor leaning monolith pair framing the right cavern wall (`CITRINE`).
        (
            f(110, -20, -6),
            [132, 0, 62],
            FacetSpec::new(6, 1680, 84, 580, 100, 11),
            f(102, -16, -6),
            [122, -4, 52],
            FacetSpec::new(6, 1660, 84, 540, 80, 13),
            CITRINE,
        ),
        // Mid-back right-to-left crisscrossing floor girder pair (`ROSE`).
        (
            f(136, 8, -5),
            [108, 52, 30],
            FacetSpec::new(5, 1700, 85, 480, 90, 14),
            f(130, 2, -5),
            [100, 48, 34],
            FacetSpec::new(6, 1720, 85, 480, 110, 13),
            ROSE,
        ),
        // Left-wall sweeping diagonal flank girder pair (`JADE`).
        (
            [92, 86, 12],
            [128, 48, 58],
            FacetSpec::new(6, 1680, 84, 520, 120, 3),
            [86, 84, 16],
            [118, 54, 48],
            FacetSpec::new(5, 1660, 84, 480, 100, 5),
            JADE,
        ),
        // Far-right deep diagonal wall-to-vault girder pair (`EMBER`), clear of exit path.
        (
            [138, -22, 16],
            [154, 10, 56],
            FacetSpec::new(5, 1680, 85, 520, -90, 4),
            [132, -20, 12],
            [148, 6, 48],
            FacetSpec::new(5, 1660, 85, 500, -70, 6),
            EMBER,
        ),
    ];

    // Dense basal cauliflower rosette beds encrusting beam roots and atrium floor/walls
    // (upper-right ceiling left completely bare dark fractured host rock for Naica contrast).
    let rosettes = [
        (f(72, 58, 0), [0, 0, 1], CRYSTAL),
        (f(86, 4, 0), [0, 0, 1], SAPPHIRE),
        (f(104, -12, 0), [0, 0, 1], CITRINE),
        (f(118, 28, 0), [0, 0, 1], ROSE),
        ([82, 86, 24], [0, -1, 0], JADE),
        ([88, 58, ceil_ros], [0, 0, -1], AMETHYST),
    ];

    let mut out = Vec::new();
    for (idx, &(ga, gb, gspec, ta, tb, tspec, hue)) in hero_pairs.iter().enumerate() {
        for beam in [
            Prism::new(ga, gb, gspec, hue),
            Prism::translucent(ta, tb, tspec, hue),
        ] {
            if beam.clears_point(eye, eye_clear) {
                out.push(beam);
            }
        }
        let out_axis = dominant_axis(norm_k([gb[0] - ga[0], gb[1] - ga[1], gb[2] - ga[2]]));
        let foot = [0, 1, 2].map(|k| ga[k] + out_axis[k] * 5);
        let h = hash3(seed ^ HERO_SALT, [100 + idx as i32, 0, 0]);
        let mut shelf = Vec::new();
        build_crust_shelf(
            foot,
            out_axis,
            hue,
            seed ^ HERO_SALT,
            [100 + idx as i32, 1, 0],
            h,
            &mut shelf,
        );
        for p in shelf {
            if p.clears_point(eye, eye_clear) {
                out.push(p);
            }
        }
    }
    for (idx, &(foot, out_dir, hue)) in rosettes.iter().enumerate() {
        let mut buf = Vec::new();
        let h = hash3(seed ^ HERO_SALT, [200 + idx as i32, 0, 0]);
        build_rosette(
            foot,
            out_dir,
            hue,
            seed ^ HERO_SALT,
            [200 + idx as i32, 0, 0],
            h,
            &mut buf,
        );
        for p in buf {
            if p.clears_point(eye, eye_clear) {
                out.push(p);
            }
        }
    }
    out
}
