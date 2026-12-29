//! Naica *Cueva de los Cristales* habit builders (pure integer math, zero floats):
//! - Dense radiating cauliflower / sea-urchin **rosettes** (`12–20` multi-length faceted blades
//!   erupting from rocky nucleation mounds).
//! - Chunky tabular **crust shelves** (`4–6` overlapping broad blades) encrusting mega-beam roots
//!   and overhangs.
//! - The spawn atrium **hero formation** (colossal crisscrossing translucent-sheathed girders,
//!   dense basal cauliflower rosette beds, and an exposed dark fractured host-rock vault).

use svet_world::MaterialId;
use svet_world::hash::hash3;

use crate::cave::ROCK;
use crate::showcase::{AMETHYST, CITRINE, CRYSTAL, EMBER, JADE, ROSE, SAPPHIRE};

use super::prism::{FacetSpec, K, Prism, dominant_axis, norm_k, roll_cs, tangent_axes};

const HERO_SALT: u64 = 0xC275_7A10_0000_0006;

/// Builds a dense radiating cauliflower / sea-urchin rosette (`12..=20` tightly packed faceted
/// blades spanning `10..=38` voxels and `r = 2..=4`) erupting from a shared rocky nucleation
/// mound. Every blade carries an inner glowing core inside a translucent faceted outer sheath.
pub(super) fn build_rosette(
    foot: [i64; 3],
    out_dir: [i64; 3],
    (primary, secondary): (MaterialId, MaterialId),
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
        let mat = if ((hi >> 61) & 3) == 0 {
            secondary
        } else {
            primary
        };
        // Only the 3 central hero blades carry glowing inner cores; the surrounding 9..=17
        // cauliflower collar blades are pure translucent crystal catching internal GI light.
        if i < 3 {
            out.push(Prism::new(a, b, spec, mat));
        } else {
            out.push(Prism::translucent(a, b, spec, mat));
        }
    }
}

/// Builds a chunky tabular wall/ceiling overgrowth shelf (`4..=6` broad `r = 3..=6`,
/// `len = 10..=22` prisms) encrusting mega-beam roots and cavern overhangs.
pub(super) fn build_crust_shelf(
    foot: [i64; 3],
    out_dir: [i64; 3],
    (primary, secondary): (MaterialId, MaterialId),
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
        let mat = if i == count - 1 { secondary } else { primary };
        // One central shelf blade glows; the flanking plates stay pure translucent crystal.
        if i == 0 {
            out.push(Prism::new(a, b, spec, mat));
        } else {
            out.push(Prism::translucent(a, b, spec, mat));
        }
    }
}

/// Builds the Naica-inspired spawn atrium hero formation: seven colossal crisscrossing
/// translucent-sheathed faceted mega-beams, six dense basal cauliflower rosette beds and root
/// crusts across all seven hues, and an exposed dark fractured host-rock vault overhead on the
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

    type HeroBeam = ([i64; 3], [i64; 3], FacetSpec, MaterialId, MaterialId);
    let hero_beams: [HeroBeam; 7] = [
        // Iconic foreground-left to upper-center-back Naica selenite girder (`CRYSTAL`).
        (
            f(74, 78, -6),
            [130, 32, 70],
            FacetSpec::new(8, 1780, 84, 560, 140, 2),
            CRYSTAL,
            SAPPHIRE,
        ),
        // Colossal low foreground sweeping right-to-left bridge (`SAPPHIRE`), showing flat
        // faceted bevels and translucent sheath depth right across the lower frame.
        (
            f(84, -14, -5),
            [116, 56, 26],
            FacetSpec::new(7, 1750, 84, 520, -120, 5),
            SAPPHIRE,
            CRYSTAL,
        ),
        // Left-ceiling plunging girder crisscrossing right behind the icy beam (`AMETHYST`).
        (
            [100, 68, ceil_l + 6],
            [128, 38, 12],
            FacetSpec::new(7, 1720, 84, 540, -160, 7),
            AMETHYST,
            ROSE,
        ),
        // Towering right-floor leaning monolith framing the right cavern wall (`CITRINE`).
        (
            f(110, -20, -6),
            [132, 0, 62],
            FacetSpec::new(7, 1680, 84, 580, 100, 11),
            CITRINE,
            EMBER,
        ),
        // Mid-back right-to-left crisscrossing floor girder (`ROSE`).
        (
            f(130, 2, -5),
            [100, 48, 34],
            FacetSpec::new(6, 1720, 85, 480, 110, 13),
            ROSE,
            AMETHYST,
        ),
        // Left-wall sweeping diagonal flank girder (`JADE`) rising up-and-back from the left
        // wall rosette bed without crowding the immediate foreground left lens.
        (
            [92, 86, 12],
            [128, 48, 58],
            FacetSpec::new(6, 1680, 84, 520, 120, 3),
            JADE,
            CRYSTAL,
        ),
        // Far-right deep diagonal wall-to-vault girder (`EMBER`), clear of exit flight path.
        (
            [138, -22, 16],
            [154, 10, 56],
            FacetSpec::new(6, 1680, 85, 520, -90, 4),
            EMBER,
            CITRINE,
        ),
    ];

    // Dense basal cauliflower rosette beds encrusting beam roots and atrium floor/walls
    // (upper-right ceiling left completely bare dark fractured host rock for Naica contrast).
    let rosettes = [
        (f(72, 58, 0), [0, 0, 1], (CRYSTAL, SAPPHIRE)),
        (f(86, 4, 0), [0, 0, 1], (SAPPHIRE, CRYSTAL)),
        (f(104, -12, 0), [0, 0, 1], (CITRINE, EMBER)),
        (f(118, 28, 0), [0, 0, 1], (ROSE, AMETHYST)),
        ([82, 86, 24], [0, -1, 0], (JADE, CRYSTAL)),
        ([88, 58, ceil_ros], [0, 0, -1], (AMETHYST, ROSE)),
    ];

    let mut out = Vec::new();
    for (idx, &(a, b, spec, mat, sec)) in hero_beams.iter().enumerate() {
        let beam = Prism::new(a, b, spec, mat);
        if beam.clears_point(eye, eye_clear) {
            out.push(beam);
        }
        let out_axis = dominant_axis(norm_k([b[0] - a[0], b[1] - a[1], b[2] - a[2]]));
        let foot = [0, 1, 2].map(|k| a[k] + out_axis[k] * 5);
        let h = hash3(seed ^ HERO_SALT, [100 + idx as i32, 0, 0]);
        let mut shelf = Vec::new();
        build_crust_shelf(
            foot,
            out_axis,
            (mat, sec),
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
    for (idx, &(foot, out_dir, hues)) in rosettes.iter().enumerate() {
        let mut buf = Vec::new();
        let h = hash3(seed ^ HERO_SALT, [200 + idx as i32, 0, 0]);
        build_rosette(
            foot,
            out_dir,
            hues,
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
