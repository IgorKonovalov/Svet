//! Two-tier `15.0 m`-span (`300`-voxel) Gothic flying buttresses, outer buttress uprights,
//! `40`-voxel (`2.00 m`) projecting channeled stone gargoyle waterspouts, and open-arched
//! crocketed pinnacle tabernacles along the Nave, Choir and radiating Chevet (`ADR-0132`,
//! `Plan 0177 Phase 3`, `Plan 0222 Phase 2`).
//!
//! Structural flyer thicknesses expand analytically by `pad = cell_edge / 2` during
//! `coarse_chunk` evaluation so every `15 m` flying-buttress arch remains unbroken across
//! clip levels `1..3` (`e = 2, 4, 8`).

use crate::Rows;
use crate::ashlar::ashlar_skin_at;
use crate::plan::{
    APSE_CX, APSE_CY, CHOIR_END_X, CROSSING_END_X, CROSSING_START_X, GROUND_STORY_TOP_Z,
    NAVE_START_X, PIER_XS,
};
use svet_world::{AIR, MaterialId};

/// Inner clerestory wall anchor half-distance (`144` voxels = `7.20 m` from centerline).
pub const FLYER_INNER_Y: i32 = 144;
/// Outer buttress upright inner face (`444` voxels = `22.20 m` from centerline -> exact `300`-voxel = `15.00 m` flyer span).
pub const FLYER_OUTER_Y: i32 = 444;
/// Exact horizontal clear span of each single-flight Jean Ravy flying buttress (`300` voxels = `15.00 m`).
pub const FLYER_SPAN_VOXELS: i32 = FLYER_OUTER_Y - FLYER_INNER_Y;
const _: () = assert!(FLYER_SPAN_VOXELS == 300, "15.00 m flying buttress span");

/// Top finial elevation of the crocketed outer buttress pinnacles (`34.40 m`).
pub const PINNACLE_TOP_Z: i32 = 688;
/// Outward projection in `5 cm` voxels of the channeled stone gargoyle waterspouts beyond
/// the `d = 364` upper buttress upright face (`40` voxels = `2.00 m`, `d in 364..=404`).
pub const GARGOYLE_SPOUT_LEN: i32 = 40;
/// Maximum outward reach `d` from [`FLYER_INNER_Y`] including the `40`-voxel gargoyle spout.
pub const BUTTRESS_MAX_D: i32 = 364 + GARGOYLE_SPOUT_LEN;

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

/// Evaluates the `40`-voxel (`2.00 m`) projecting channeled stone gargoyle waterspout at
/// gutter level (`d in [365, 404]`, `z in [526, 540)`, `pad == 0`, Photo `02`).
#[inline]
fn buttress_gargoyle_spout_at(d: i32, thick_u: i32, z: i32, rows: &Rows) -> Option<MaterialId> {
    if !(365..=BUTTRESS_MAX_D).contains(&d) || !(526..540).contains(&z) || thick_u > 3 {
        return None;
    }
    // Moulded corbel bracket (`d in [365, 376]`):
    if d <= 376 {
        if z < 526 + (d - 365) / 3 || z >= 538 {
            return None;
        }
        return Some(if z <= 529 {
            rows.soffit_patina
        } else {
            rows.trim
        });
    }
    // Slender channeled waterspout neck & sculpted gargoyle head (`d in [377, 404]`):
    let head = d >= 396;
    let max_u = if head { 3 } else { 2 };
    if thick_u > max_u {
        return None;
    }
    let z_lo = if head { 529 } else { 531 };
    let z_hi = if head { 539 } else { 538 };
    if !(z_lo..z_hi).contains(&z) {
        return None;
    }
    // Top rainwater channel groove and open gargoyle mouth at `pad == 0`:
    if thick_u == 0 && ((z == 537 && d < 400) || (head && z == 533 && d >= 400)) {
        return Some(AIR);
    }
    Some(if z == z_lo {
        rows.soffit_patina
    } else {
        rows.trim
    })
}

/// Evaluates the open-arched Gothic pinnacle tabernacle (`z in [544, 604)`) and crocketed
/// spire finial (`z in [604, 688]`) crowning each outer buttress upright (`d ~ 332`).
#[inline]
fn pinnacle_tabernacle_at(
    d: i32,
    thick_u: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let pd = (d - 332).abs();
    // 1. Open 4-post pinnacle tabernacle niche (`z in [544, 604)`, Photo `02`):
    if z < 604 {
        if pd > 15 + pad || thick_u > 11 + pad {
            return None;
        }
        if pad > 0 || z < 550 {
            return Some(rows.trim);
        }
        // 4 crocketed triangular gablets crowning the tabernacle arches (`z in [586, 604)`):
        if z >= 586 {
            let gable_d = 604 - thick_u * 2;
            let gable_u = 604 - (pd * 6) / 5;
            if z <= gable_d.max(gable_u) {
                return Some(if z < 590 && pd < 11 && thick_u < 8 {
                    rows.soffit_patina
                } else {
                    rows.trim
                });
            }
            return None;
        }
        // Central sculpted saint statue silhouette standing inside the open tabernacle:
        if pd <= 3 && thick_u <= 3 && z < 582 {
            return Some(rows.trim);
        }
        // 4 corner colonnette shafts (`pd >= 11 && thick_u >= 8`):
        if pd >= 11 && thick_u >= 8 {
            return Some(rows.trim);
        }
        // Pointed Gothic tabernacle arch heads on all 4 faces (`z in [574, 586)`):
        let arch_front = 586 - thick_u * 2;
        let arch_side = 586 - (pd * 3) / 2;
        if (pd >= 11 && z >= arch_front) || (thick_u >= 8 && z >= arch_side) {
            return Some(if z < 580 {
                rows.soffit_patina
            } else {
                rows.trim
            });
        }
        return Some(AIR);
    }

    // 2. Tapered crocketed spire finial (`z in [604, 688 + pad]`):
    let h = z - 604;
    let max_h = (PINNACLE_TOP_Z - 604 + pad).max(1);
    let allow_r = ((14 * (max_h - h)) / max_h).max(2) + pad;
    let crocket = if pad == 0 && h % 14 < 3 { 2 } else { 0 };
    (pd <= allow_r + crocket && thick_u <= allow_r + crocket).then_some(rows.trim)
}

/// Evaluates the 2D profile `(d_outward, z)` of a two-tier `15 m` flying buttress + outer
/// upright pier + `40`-voxel gargoyle spout + open pinnacle tabernacle.
#[inline]
fn flyer_profile_at(
    (x, y): (i32, i32),
    d: i32,
    thick_u: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if d < 0 || d > BUTTRESS_MAX_D + pad || z < 0 || z > PINNACLE_TOP_Z + pad {
        return None;
    }

    // Projecting `40`-voxel stone gargoyle waterspout (`d in [365, 404]`, `pad == 0`):
    if pad == 0
        && d > 364
        && (526..540).contains(&z)
        && let Some(m) = buttress_gargoyle_spout_at(d, thick_u, z, rows)
    {
        return Some(m);
    }

    // 1. Outer stepped buttress upright pier (`d in [300, 392]`) and pinnacle (`z in [544, 688]`).
    if d >= FLYER_SPAN_VOXELS - pad {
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
        if z >= 544 {
            return pinnacle_tabernacle_at(d, thick_u, z, pad, rows);
        }
        if d < min_d || d > max_d || thick_u > 12 + pad {
            return None;
        }
        if z < 24 || (254..262).contains(&z) || (414..422).contains(&z) {
            if pad == 0
                && thick_u <= 1
                && ((z == 259 && (382..=383).contains(&d))
                    || (z == 419 && (368..=369).contains(&d)))
            {
                return Some(rows.facade_flood);
            }
            return Some(rows.plinth);
        }
        if (536..544).contains(&z) {
            return Some(rows.trim);
        }
        if pad == 0 {
            let skin_d = (max_d - d).min(12 - thick_u).max(0);
            let sheltered =
                (251..254).contains(&z) || (411..414).contains(&z) || (532..536).contains(&z);
            return Some(ashlar_skin_at(x, y, z, skin_d, sheltered, rows));
        }
        return Some(rows.ashlar);
    }

    // 2. Two-tier `300`-voxel (`15.00 m`) flying-buttress arches leaping over tribune & chapel roofs!
    if z < GROUND_STORY_TOP_Z || thick_u > 7 + pad {
        return None;
    }
    let dc = d.clamp(0, FLYER_SPAN_VOXELS);
    let camber = (dc * (FLYER_SPAN_VOXELS - dc)) / 590;

    let lo_1 = 496 - (dc * 152) / FLYER_SPAN_VOXELS + camber;
    let hi_1 = lo_1 + 14;
    if z >= lo_1 - pad && z <= hi_1 + pad {
        if z >= hi_1 - 3 {
            return Some(rows.trim);
        }
        if pad == 0 && z <= lo_1 + 1 {
            return Some(rows.soffit_patina);
        }
        return Some(rows.ashlar);
    }

    let lo_2 = 628 - (dc * 164) / FLYER_SPAN_VOXELS + camber;
    let hi_2 = lo_2 + 14;
    if z >= lo_2 - pad && z <= hi_2 + pad {
        if z >= hi_2 - 3 {
            return Some(rows.trim);
        }
        if pad == 0 && z <= lo_2 + 1 {
            return Some(rows.soffit_patina);
        }
        return Some(rows.ashlar);
    }

    if pad == 0 && z > hi_1 && z < lo_2 && thick_u <= 3 {
        let local = dc.rem_euclid(36);
        if (15..=20).contains(&local) || z >= lo_2 - 6 {
            return Some(rows.trim);
        }
    }

    None
}

/// Evaluates all straight Nave (`Bays 2..=8`), straight Choir (`Bays 10..=14`) and radial
/// eastern Chevet two-tier `15 m` flying buttresses, open pinnacle tabernacles and `40`-voxel
/// gargoyle waterspouts at `(x, y, z)`.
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

    if (NAVE_START_X - 16 - pad..CHOIR_END_X + 16 + pad).contains(&x) {
        let d = tdy.abs() / 2 - FLYER_INNER_Y;
        if d >= 0 && d <= BUTTRESS_MAX_D + pad {
            for &px in &PIER_XS[1..] {
                if px == CROSSING_START_X || px == CROSSING_END_X {
                    continue;
                }
                let ux = (x - px).abs();
                if ux <= 12 + pad
                    && let Some(m) = flyer_profile_at((x, y), d, ux, z, pad, rows)
                {
                    return Some(m);
                }
            }
        }
    }

    if x >= APSE_CX - pad {
        let r = two_r / 2;
        let d = r - FLYER_INNER_Y;
        if d >= 0 && d <= BUTTRESS_MAX_D + pad {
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
                    && let Some(m) = flyer_profile_at((x, y), d, perp, z, pad, rows)
                {
                    return Some(m);
                }
            }
        }
    }

    None
}
