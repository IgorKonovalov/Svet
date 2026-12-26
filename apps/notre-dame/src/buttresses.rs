//! Two-tier `15.0 m`-span (`300`-voxel) Gothic flying buttresses, outer buttress uprights
//! and crocketed stone pinnacles along the Nave, Choir and radiating Chevet (`ADR-0132`,
//! `Plan 0177 Phase 3`).
//!
//! Structural flyer thicknesses expand analytically by `pad = cell_edge / 2` during
//! `coarse_chunk` evaluation so every `15 m` flying-buttress arch remains unbroken across
//! clip levels `1..3` (`e = 2, 4, 8`).

use crate::Rows;
use crate::plan::{
    APSE_CX, APSE_CY, CHOIR_END_X, CROSSING_END_X, CROSSING_START_X, GROUND_STORY_TOP_Z,
    NAVE_START_X, PIER_XS,
};
use svet_world::MaterialId;

/// Inner clerestory wall anchor half-distance (`144` voxels = `7.20 m` from centerline).
pub const FLYER_INNER_Y: i32 = 144;
/// Outer buttress upright inner face (`444` voxels = `22.20 m` from centerline -> exact `300`-voxel = `15.00 m` flyer span).
pub const FLYER_OUTER_Y: i32 = 444;
/// Exact horizontal clear span of each single-flight Jean Ravy flying buttress (`300` voxels = `15.00 m`).
pub const FLYER_SPAN_VOXELS: i32 = FLYER_OUTER_Y - FLYER_INNER_Y;
const _: () = assert!(FLYER_SPAN_VOXELS == 300, "15.00 m flying buttress span");

/// Top finial elevation of the crocketed outer buttress pinnacles (`34.40 m`).
pub const PINNACLE_TOP_Z: i32 = 688;

/// Eight radial Q14 unit vectors `(cos theta, sin theta)` around the eastern semicircular
/// Chevet (`-76 deg .. +76 deg`) carrying radiating `15 m` flying buttresses and pinnacles.
const CHEVET_FLYER_RAYS_Q14: [[i32; 2]; 8] = [
    [3921, -15908],
    [9307, -13484],
    [13484, -9307],
    [15908, -3921],
    [15908, 3921],
    [13484, 9307],
    [9307, 13484],
    [3921, 15908],
];

/// Evaluates the 2D profile `(d_outward, z)` of a two-tier `15 m` flying buttress + outer
/// upright pier + crocketed Gothic pinnacle (`d_outward` measured outward from `0` at the
/// clerestory wall `144` to `300` at the outer upright inner face `444`, and `300..392` across
/// the upright pier and pinnacle).
#[inline]
fn flyer_profile_at(d: i32, thick_u: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if d < 0 || d > 396 + pad || z < 0 || z > PINNACLE_TOP_Z + pad {
        return None;
    }

    // 1. Outer stepped buttress upright pier (`d in [300, 392]`, i.e., `|dy| in [444, 536]`)
    // and tapered crocketed Gothic pinnacle (`z in [544, 688]`).
    if d >= FLYER_SPAN_VOXELS - pad {
        // Below `z = 236`, avoid overlapping the chapel interior (`|dy| < 464`, i.e., `d < 320`):
        // below `z = 236` the exterior pier projects outward from the outer chapel wall (`d >= 340`),
        // then steps inward over the solid chapel transverse wall roof at `z >= 236` to `d = 300`!
        let min_d = if z < GROUND_STORY_TOP_Z {
            344 - pad
        } else {
            FLYER_SPAN_VOXELS - pad
        };
        let max_d = if z < 260 {
            392 + pad
        } else if z < 420 {
            378 + pad
        } else {
            364 + pad
        };
        if d < min_d || d > max_d {
            return None;
        }
        let pier_half_w = 12 + pad;
        if thick_u > pier_half_w {
            return None;
        }

        if z < 544 {
            if z < 24 || (254..262).contains(&z) || (414..422).contains(&z) {
                return Some(rows.plinth);
            }
            if (536..544).contains(&z) {
                return Some(rows.trim);
            }
            return Some(rows.ashlar);
        }

        // Tapered crocketed Gothic stone pinnacle (`z in [544, 688 + pad]`) centered at `d = 330`:
        let h = (z - 544).max(0);
        let max_h = (PINNACLE_TOP_Z - 544 + pad).max(1);
        let allow_r = ((16 * (max_h - h)) / max_h).max(2) + pad;
        let pd = (d - 330).abs();
        // Crocket buds projecting 2 voxels every 18 voxels up the spire edges:
        let crocket = if h % 18 < 4 { 2 } else { 0 };
        if pd <= allow_r + crocket && thick_u <= allow_r + crocket {
            return Some(rows.trim);
        }
        return None;
    }

    // 2. Two-tier `300`-voxel (`15.00 m`) flying-buttress arches leaping over tribune & chapel roofs!
    if z < GROUND_STORY_TOP_Z {
        return None;
    }
    let flyer_half_w = 7 + pad;
    if thick_u > flyer_half_w {
        return None;
    }

    // Graceful upward Gothic arch camber (`0` at `d = 0` and `d = 300`, `+38` voxels at mid-span).
    let dc = d.clamp(0, FLYER_SPAN_VOXELS);
    let camber = (dc * (FLYER_SPAN_VOXELS - dc)) / 590;

    // Lower flyer arch: springs at `(d = 300, z = 344)` -> meets clerestory shaft at `(d = 0, z = 496)`.
    let lo_1 = 496 - (dc * 152) / FLYER_SPAN_VOXELS + camber;
    let hi_1 = lo_1 + 14;
    if z >= lo_1 - pad && z <= hi_1 + pad {
        return Some(if z >= hi_1 - 3 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    // Upper flyer arch: springs at `(d = 300, z = 464)` -> braces high vault thrust at `(d = 0, z = 628)`.
    let lo_2 = 628 - (dc * 164) / FLYER_SPAN_VOXELS + camber;
    let hi_2 = lo_2 + 14;
    if z >= lo_2 - pad && z <= hi_2 + pad {
        return Some(if z >= hi_2 - 3 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    // Slender open stone tracery colonnettes connecting lower and upper flyers every `36` voxels
    // (`pad == 0` detail so coarse clip cells keep clean two-tier parallel arches).
    if pad == 0 && z > hi_1 && z < lo_2 && thick_u <= 3 {
        let local = dc.rem_euclid(36);
        if (15..=20).contains(&local) || z >= lo_2 - 6 {
            return Some(rows.trim);
        }
    }

    None
}

/// Evaluates all straight Nave (`Bays 2..=8`), straight Choir (`Bays 10..=14`) and radial
/// eastern Chevet two-tier `15 m` flying buttresses and pinnacles at `(x, y, z)`.
pub fn flying_buttresses_at(
    x: i32,
    y: i32,
    tdy: i32,
    two_r: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if z < 0 || z > PINNACLE_TOP_Z + pad {
        return None;
    }

    // 1. Straight Nave and Choir flying buttresses at pier stations (skipping the Transept arms:
    // `1,276` and `1,556` sit against the projecting Transept walls, so flyers stand on
    // `px in {296, 436, 576, 716, 856, 996, 1136}` and `{1670, 1784, 1898, 2012, 2126}`).
    if (NAVE_START_X - 16 - pad..CHOIR_END_X + 16 + pad).contains(&x) {
        let d = tdy.abs() / 2 - FLYER_INNER_Y;
        if d >= 0 && d <= 396 + pad {
            for &px in &PIER_XS[1..] {
                if px == CROSSING_START_X || px == CROSSING_END_X {
                    continue;
                }
                let ux = (x - px).abs();
                if ux <= 12 + pad
                    && let Some(m) = flyer_profile_at(d, ux, z, pad, rows)
                {
                    return Some(m);
                }
            }
        }
    }

    // 2. Radiating Chevet `15 m` flying buttresses & pinnacles around `(APSE_CX, APSE_CY)`.
    if x >= APSE_CX - pad {
        let r = two_r / 2;
        let d = r - FLYER_INNER_Y;
        if d >= 0 && d <= 396 + pad {
            let dx = x - APSE_CX;
            let dy = y - APSE_CY;
            for [ux_q, uy_q] in CHEVET_FLYER_RAYS_Q14 {
                let along =
                    (i64::from(dx) * i64::from(ux_q) + i64::from(dy) * i64::from(uy_q)) >> 14;
                if along < 0 {
                    continue;
                }
                let perp = ((i64::from(dx) * i64::from(-uy_q) + i64::from(dy) * i64::from(ux_q))
                    .abs()
                    >> 14) as i32;
                if perp <= 12 + pad
                    && let Some(m) = flyer_profile_at(d, perp, z, pad, rows)
                {
                    return Some(m);
                }
            }
        }
    }

    None
}
