//! Batten-seamed `55 deg` `metallic` weathered-lead roof tables, ornate pierced lead ridge
//! cresting (*faitage*), lead-lined parapet gutters, end-wall gables and shaft-lit attic
//! dormer lucarnes enclosing *"La Foret"* (`ADR-0132`, `Plan 0178 Phase 2`).
//!
//! All surfaces evaluate in pure `5 cm` integer arithmetic (`pad == 0` exact voxels,
//! `pad = cell_edge / 2` analytical thickening across coarse clip levels `1..3`).

use crate::Rows;
use crate::carpentry::{
    ATTIC_X_END, ATTIC_X_START, ROOF_HALF_SPAN, ROOF_RIDGE_Z, SECONDARY_SPACING,
    TRANSEPT_HALF_SPAN, WALL_PLATE_Z, roof_slope_z, transept_slope_z,
};
use crate::plan::{
    APSE_CX, APSE_CY, CHOIR_END_X, CROSSING_MID_X, TRANSEPT_INNER_Y, WEST_MASSIF_END_X,
};
use svet_world::MaterialId;

/// Top elevation of the ornate pierced lead ridge cresting (*faitage*, `44.40 m`).
pub const ROOF_CREST_TOP_Z: i32 = ROOF_RIDGE_Z + 22;
/// Outer half-width of the stone eave parapet kerb bounding the lead rainwater gutter (`7.20 m`).
pub const ROOF_PARAPET_HALF_W: i32 = 144;
/// Outer half-width of the Transept stone eave parapet kerb (`8.20 m`).
pub const TRANSEPT_PARAPET_HALF_W: i32 = 164;

/// Longitudinal `x` centers of the symmetrical North and South attic dormer lucarnes
/// (*lucarnes des combles*), centered mid-bay between primary trusses (`TRUSS_X0 + k * 85 + 42`).
pub const DORMER_XS: [i32; 9] = [307, 477, 647, 817, 987, 1157, 1667, 1837, 2007];
/// Half-width of each dormer lucarne clear daylight aperture (`13` voxels -> `1.25 m` wide).
pub const DORMER_OPEN_HALF_W: i32 = 13;
/// Sill elevation of each dormer lucarne aperture (`36.30 m`).
pub const DORMER_SILL_Z: i32 = 726;
/// Peak inner soffit elevation of each pointed dormer hood (`38.80 m`).
pub const DORMER_PEAK_Z: i32 = 776;
/// Transverse distance `v` from the ridge where the vertical dormer window face sits (`5.00 m`).
pub const DORMER_FACE_V: i32 = 100;

/// Outer pitched hood elevation of a dormer lucarne at longitudinal offset `du = |x - x_d|`.
#[inline]
pub const fn dormer_hood_z(du: i32) -> i32 {
    let d = if du < 0 {
        0
    } else if du > 16 {
        16
    } else {
        du
    };
    DORMER_PEAK_Z + 3 - (d * 18) / 14
}

/// Returns the signed offset `x - x_d` from the nearest dormer lucarne if `x` lies within
/// `max_half` voxels of any dormer station in [`DORMER_XS`].
#[inline]
pub fn nearest_dormer_dx(x: i32, max_half: i32) -> Option<i32> {
    for xd in DORMER_XS {
        let dx = x - xd;
        if dx.abs() <= max_half {
            return Some(dx);
        }
    }
    None
}

/// Tests whether `(x, v, z)` lies inside an open dormer lucarne aperture channel where both
/// roof sheathing and secondary rafters step aside to admit angled daylight shafts.
#[inline]
pub fn in_dormer_aperture(x: i32, v: i32, z: i32) -> bool {
    let Some(dx) = nearest_dormer_dx(x, DORMER_OPEN_HALF_W - 1) else {
        return false;
    };
    let du = dx.abs();
    let hood_inner = dormer_hood_z(du) - 3;
    let v_join = ROOF_HALF_SPAN - ((hood_inner - WALL_PLATE_Z) * 7) / 10;
    v >= v_join && v <= DORMER_FACE_V + 1 && z >= DORMER_SILL_Z && z < hood_inner
}

/// Evaluates the projecting lead dormer lucarne housing (pitched gable hood, side cheeks,
/// sill flashing and ridge finial) at `(x, v, z)`.
#[inline]
fn dormer_housing_at(x: i32, v: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    let dx = nearest_dormer_dx(x, DORMER_OPEN_HALF_W + 3 + pad)?;
    let du = dx.abs();
    if !(56 - pad..=DORMER_FACE_V + 4 + pad).contains(&v) {
        return None;
    }
    let hood_outer = dormer_hood_z(du);
    let hood_inner = hood_outer - 3;
    let z_slope = roof_slope_z(v);
    let v_join = ROOF_HALF_SPAN - ((hood_outer - WALL_PLATE_Z) * 7) / 10;

    // Outside the hood's vertical span or buried behind the roof-to-hood valley:
    if v < v_join - 4 - pad || z > hood_outer + 8 + pad || z < z_slope.min(DORMER_SILL_Z - 3) - pad
    {
        return None;
    }

    // Finial crest along the dormer gable ridge (`du <= 1`, projecting `+6` voxels above hood):
    if du <= 1 + pad
        && v >= v_join
        && v <= DORMER_FACE_V + 2
        && z > hood_outer
        && z <= hood_outer + 6 + pad
    {
        if pad == 0 && v < DORMER_FACE_V - 2 && (v + z) % 4 == 0 {
            return None;
        }
        return Some(rows.lead_crest);
    }

    // Pitched lead dormer roof hood (`z in [hood_inner - pad, hood_outer + pad]`):
    if du <= DORMER_OPEN_HALF_W + 3 + pad
        && v <= DORMER_FACE_V + 3 + pad
        && z >= hood_inner - pad
        && z <= hood_outer + pad
    {
        return Some(if du <= 1 || v > DORMER_FACE_V {
            rows.lead_crest
        } else {
            rows.lead_batten
        });
    }

    // Lead side cheeks (`du in [13, 16]`): solid enclosure between the main `55 deg` roof
    // slope below and the dormer hood above!
    if du >= DORMER_OPEN_HALF_W - pad
        && du <= DORMER_OPEN_HALF_W + 3 + pad
        && v <= DORMER_FACE_V + 1 + pad
        && z >= z_slope - 1 - pad
        && z < hood_inner
    {
        return Some(rows.lead_batten);
    }

    // Lead sill flashing apron at the bottom of the dormer window (`z in [722, 726)`):
    if du <= DORMER_OPEN_HALF_W + 3 + pad
        && v >= DORMER_FACE_V - 6 - pad
        && v <= DORMER_FACE_V + 3 + pad
        && z >= DORMER_SILL_Z - 4 - pad
        && z < DORMER_SILL_Z + pad
    {
        return Some(rows.lead_batten);
    }

    None
}

/// Evaluates the ornate pierced lead ridge cresting (*faitage*) above [`ROOF_RIDGE_Z`].
#[inline]
fn ridge_cresting_at(along: i32, perp: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if perp > 1 + pad || z < ROOF_RIDGE_Z || z > ROOF_CREST_TOP_Z + pad {
        return None;
    }
    // Solid cast-lead ridge roll capping the apex (`z in [866, 872)`):
    if z < ROOF_RIDGE_Z + 6 + pad {
        return Some(rows.lead_batten);
    }
    // Pierced Gothic fleur-de-lis / trefoil cresting (`z in [872, 888]`, repeating every `12` voxels):
    let h = z - (ROOF_RIDGE_Z + 6);
    if pad > 0 {
        return (h <= 14 + pad).then_some(rows.lead_crest);
    }
    let u = along.rem_euclid(12);
    let stem = (5..=6).contains(&u) && h <= 16;
    let base_band = h <= 3;
    let mid_bar = (7..=8).contains(&h) && !(2..=3).contains(&u) && !(8..=9).contains(&u);
    let finial = (4..=7).contains(&u) && (11..=14).contains(&h);
    let side_bud = (u == 2 || u == 9) && (4..=10).contains(&h);
    if stem || base_band || mid_bar || finial || side_bud {
        return Some(rows.lead_crest);
    }
    None
}

/// Evaluates the Nave/Choir/Apse & Transept single-valued cruciform pitched roof surface
/// elevation `z_slope` and seam coordinate `along` at `(x, y)`.
#[inline]
fn cruciform_roof_surface(x: i32, y: i32, tdy: i32, two_r: i32) -> Option<(i32, i32, i32, bool)> {
    let v = tdy.abs() / 2;
    let ux = (x - CROSSING_MID_X).abs();
    let ay = y.abs();

    let nave_cand = if (ATTIC_X_START..CHOIR_END_X).contains(&x) && v <= ROOF_HALF_SPAN {
        Some((roof_slope_z(v), x, v, false))
    } else if x >= APSE_CX && two_r / 2 <= ROOF_HALF_SPAN {
        let r = two_r / 2;
        // Approximate circumferential arc index for radial lead batten seams on the Apse cone:
        let seam_coord = (x - APSE_CX) * 3 + (y - APSE_CY) * 2;
        Some((roof_slope_z(r), seam_coord, r, false))
    } else {
        None
    };

    let transept_cand = if ux <= TRANSEPT_HALF_SPAN && ay < TRANSEPT_INNER_Y + 16 {
        Some((transept_slope_z(ux), y, ux, true))
    } else {
        None
    };

    match (nave_cand, transept_cand) {
        (Some(n), Some(t)) => Some(if t.0 > n.0 { t } else { n }),
        (Some(n), None) => Some(n),
        (None, Some(t)) => Some(t),
        (None, None) => None,
    }
}

/// Evaluates parapet gutters (*cheneaux de plomb*) and dressed stone eave parapets along the
/// Nave, Choir, Transept and Apse wall tops (`z in [676, 690)`).
#[inline]
fn parapet_gutter_at(
    x: i32,
    y: i32,
    v: i32,
    two_r: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if z < WALL_PLATE_Z - pad || z >= WALL_PLATE_Z + 16 + pad {
        return None;
    }

    // 1. Straight Nave & Choir eaves (`x in [288, 2126)` outside Crossing transept arms):
    let in_transept_x = (x - CROSSING_MID_X).abs() <= TRANSEPT_PARAPET_HALF_W;
    if (WEST_MASSIF_END_X - 8..CHOIR_END_X).contains(&x) && !in_transept_x {
        if v >= ROOF_HALF_SPAN - 2 - pad && v < 140 + pad && z < WALL_PLATE_Z + 4 + pad {
            return Some(rows.lead_batten);
        }
        if v >= 139 - pad && v < ROOF_PARAPET_HALF_W + pad && z < WALL_PLATE_Z + 14 + pad {
            return Some(if z >= WALL_PLATE_Z + 11 {
                rows.trim
            } else {
                rows.ashlar
            });
        }
    }

    // 2. North & South Transept eaves (`|y| in [133, 520)`, `ux in [146, 164)`):
    let ux = (x - CROSSING_MID_X).abs();
    let ay = y.abs();
    if (ROOF_HALF_SPAN..TRANSEPT_INNER_Y + 16).contains(&ay) {
        if ux >= TRANSEPT_HALF_SPAN - 2 - pad && ux < 160 + pad && z < WALL_PLATE_Z + 4 + pad {
            return Some(rows.lead_batten);
        }
        if ux >= 159 - pad && ux < TRANSEPT_PARAPET_HALF_W + pad && z < WALL_PLATE_Z + 14 + pad {
            return Some(if z >= WALL_PLATE_Z + 11 {
                rows.trim
            } else {
                rows.ashlar
            });
        }
    }

    // 3. Semicircular Apse eaves (`x >= APSE_CX`, `r in [131, 144)`):
    if x >= APSE_CX {
        let r = two_r / 2;
        if r >= ROOF_HALF_SPAN - 2 - pad && r < 140 + pad && z < WALL_PLATE_Z + 4 + pad {
            return Some(rows.lead_batten);
        }
        if r >= 139 - pad && r < ROOF_PARAPET_HALF_W + pad && z < WALL_PLATE_Z + 14 + pad {
            return Some(if z >= WALL_PLATE_Z + 11 {
                rows.trim
            } else {
                rows.ashlar
            });
        }
    }

    None
}

/// Evaluates all `55 deg` metallic weathered-lead roof tables, raised batten seams, ornate
/// ridge cresting, parapet gutters, end-wall gables and shaft-lit attic dormer lucarnes at
/// `(x, y, z)`.
pub fn roof_at(
    x: i32,
    y: i32,
    tdy: i32,
    two_r: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if z < WALL_PLATE_Z - 4 - pad || z > ROOF_CREST_TOP_Z + pad {
        return None;
    }

    let v = tdy.abs() / 2;
    let ux = (x - CROSSING_MID_X).abs();
    let ay = y.abs();

    // 1. West Gable wall sealing the west end of the Nave roof (`x in [156, 166)`) between
    // the twin West Towers (`|y| <= 133`).
    if (ATTIC_X_START - 8 - pad..ATTIC_X_START + 2 + pad).contains(&x) && v <= ROOF_HALF_SPAN + pad
    {
        let top = roof_slope_z(v) + 3 + pad;
        if z >= WALL_PLATE_Z - pad && z <= top {
            return Some(if z >= top - 3 {
                rows.lead_batten
            } else {
                rows.ashlar
            });
        }
    }

    // 2. North and South Transept inner attic gables (`|y| in [504, 520)`) sealing both
    // Transept ends cleanly up to the `43.3 m` pitched Transept roof ridge.
    if ux <= TRANSEPT_HALF_SPAN + pad
        && (TRANSEPT_INNER_Y - pad..TRANSEPT_INNER_Y + 16 + pad).contains(&ay)
    {
        let top = transept_slope_z(ux) + 3 + pad;
        if z >= WALL_PLATE_Z - pad && z <= top {
            return Some(if z >= top - 3 {
                rows.lead_batten
            } else {
                rows.ashlar
            });
        }
    }

    // 3. Projecting attic dormer lucarnes along Nave and Choir slopes (`pad == 0` open window,
    // `pad > 0` solid lead housing preserving silhouette in coarse mips).
    if (ATTIC_X_START..ATTIC_X_END).contains(&x)
        && let Some(m) = dormer_housing_at(x, v, z, pad, rows)
    {
        return Some(m);
    }

    // 4. Ornate pierced lead ridge cresting (*faitage*) along Nave/Choir and Transept ridges,
    // stopping cleanly at the octagonal crossing *fleche* pedestal (`|x - 1416| <= 54, |y| <= 54`).
    if z >= ROOF_RIDGE_Z && !(ux <= 54 && ay <= 54) {
        if (ATTIC_X_START..CHOIR_END_X + 2).contains(&x)
            && let Some(m) = ridge_cresting_at(x, v, z, pad, rows)
        {
            return Some(m);
        }
        if ay < TRANSEPT_INNER_Y + 14
            && let Some(m) = ridge_cresting_at(y, ux, z, pad, rows)
        {
            return Some(m);
        }
    }

    // 5. Main `55 deg` watertight cruciform pitched lead roof & raised batten seams.
    if let Some((z_slope, along, slope_v, is_transept)) = cruciform_roof_surface(x, y, tdy, two_r) {
        // Skip the main roof slope inside an open Nave/Choir dormer lucarne aperture (`pad == 0`):
        if pad == 0 && !is_transept && x < CHOIR_END_X && in_dormer_aperture(x, v, z) {
            return None;
        }

        // Raised vertical lead batten seam rolls (*tasseaux*) every `17` voxels (`0.85 m`) +
        // horizontal cast-lead table lap joints every `44` voxels (`2.20 m`):
        let on_batten = along.rem_euclid(SECONDARY_SPACING) < 2;
        let on_lap = (slope_v + 6).rem_euclid(44) < 2;
        let outer_z = z_slope + if on_batten { 5 } else { 3 } + pad;
        let inner_z = z_slope - 1 - pad;

        if z >= inner_z && z <= outer_z {
            if pad == 0 && z == inner_z {
                return Some(rows.oak_plank);
            }
            if on_batten || on_lap || slope_v >= ROOF_HALF_SPAN - 3 {
                return Some(rows.lead_batten);
            }
            return Some(rows.lead_plate);
        }
    }

    // 6. Lead-lined parapet rainwater gutters & dressed stone eave parapet kerbs.
    parapet_gutter_at(x, y, v, two_r, z, pad, rows)
}
