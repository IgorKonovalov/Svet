//! Batten-seamed `55 deg` `metallic` weathered-lead roof tables, ornate pierced lead ridge
//! cresting (*faitage*), lead-lined parapet gutters, coursed end-wall gables with recessed
//! stone-framed quatrefoil oculi and standing ridge-apex statues, and shaft-lit attic
//! dormer lucarnes enclosing *"La Foret"* (`ADR-0132`, `Plan 0178 Phase 2`, `Plan 0222 Phase 2`).
//!
//! All surfaces evaluate in pure `5 cm` integer arithmetic (`pad == 0` exact voxels,
//! `pad = cell_edge / 2` analytical thickening across coarse clip levels `1..3`).

use crate::Rows;
use crate::ashlar::ashlar_skin_at;
use crate::carpentry::{
    ATTIC_X_END, ATTIC_X_START, ROOF_HALF_SPAN, ROOF_RIDGE_Z, SECONDARY_SPACING,
    TRANSEPT_HALF_SPAN, WALL_PLATE_Z, roof_slope_z, transept_slope_z,
};
use crate::plan::{
    APSE_CX, APSE_CY, CHOIR_END_X, CROSSING_MID_X, TRANSEPT_INNER_Y, WEST_MASSIF_END_X,
};
use svet_world::{AIR, MaterialId};

/// Top elevation of the ornate pierced lead ridge cresting (*faitage*, `44.40 m`).
pub const ROOF_CREST_TOP_Z: i32 = ROOF_RIDGE_Z + 22;
/// Top elevation of the standing stone statue crowning the West Nave Gable peak (`45.50 m`).
pub const WEST_GABLE_STATUE_TOP_Z: i32 = ROOF_RIDGE_Z + 44;
/// Center elevation `z` of the recessed quatrefoil oculus in the West Nave Gable (`38.10 m`).
pub const WEST_GABLE_OCULUS_Z: i32 = 762;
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

/// Evaluates a recessed stone-framed 4-lobed Gothic quatrefoil oculus at local `(du, dv)`
/// with lobe center offset `lobe_off` (`10` on West Gable, `7` on Transept gables), clear lobe
/// radius `r_lobe`, inward wall `depth` (`0..wall_t`), and dark `rows.slate` attic weather
/// louver backing across the innermost `2` voxels so attic watertightness stays unbroken.
#[inline]
pub fn quatrefoil_oculus_at(
    du: i32,
    dv: i32,
    (lobe_off, r_lobe): (i32, i32),
    (depth, recess_d): (i32, i32),
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let d2_core = du * du + dv * dv;
    let d2_top = du * du + (dv - lobe_off) * (dv - lobe_off);
    let d2_bot = du * du + (dv + lobe_off) * (dv + lobe_off);
    let d2_left = (du + lobe_off) * (du + lobe_off) + dv * dv;
    let d2_right = (du - lobe_off) * (du - lobe_off) + dv * dv;
    let min_lobe_d2 = d2_top.min(d2_bot).min(d2_left).min(d2_right);

    let r_core = r_lobe + 1;
    let r_frame_lobe = r_lobe + 5 + pad;
    let r_frame_core = r_core + 5 + pad;
    if d2_core > r_frame_core * r_frame_core && min_lobe_d2 > r_frame_lobe * r_frame_lobe {
        return None;
    }

    let r_clear_lobe = (r_lobe - pad).max(3);
    let r_clear_core = (r_core - pad).max(4);
    let in_clear =
        d2_core < r_clear_core * r_clear_core || min_lobe_d2 < r_clear_lobe * r_clear_lobe;
    if !in_clear {
        // Stepped quatrefoil stone frame with sheltered soffit patina on inner upper cusps:
        if pad == 0 && depth >= 3 && dv >= 0 && min_lobe_d2 < (r_lobe + 2) * (r_lobe + 2) {
            return Some(rows.soffit_patina);
        }
        return Some(rows.trim);
    }
    if pad > 0 || depth >= recess_d {
        return Some(rows.slate);
    }
    Some(AIR)
}

/// Evaluates the standing limestone statue + moulded octagonal pedestal crowning the peak
/// of the West Nave Gable (`x in [156, 164)`, `|y| <= 5`, `z in [867, 910]`, Photo `04`).
#[inline]
fn west_gable_apex_statue_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if !(156 - pad..ATTIC_X_START).contains(&x)
        || !(ROOF_RIDGE_Z + 1..=WEST_GABLE_STATUE_TOP_Z + pad).contains(&z)
    {
        return None;
    }
    let ay = y.abs();
    if ay > 5 + pad {
        return None;
    }
    if z <= ROOF_RIDGE_Z + 9 {
        return Some(if pad == 0 && z == ROOF_RIDGE_Z + 6 {
            rows.soffit_patina
        } else {
            rows.trim
        });
    }
    if z <= ROOF_RIDGE_Z + 38 {
        let on_body = ay <= 3 + pad && (157 - pad..162 + pad).contains(&x);
        let on_wing =
            z >= ROOF_RIDGE_Z + 24 && ay <= 4 + pad && (160 - pad..ATTIC_X_START).contains(&x);
        if on_body || on_wing {
            return Some(rows.trim);
        }
        return None;
    }
    (ay <= 2 + pad && (158 - pad..162 + pad).contains(&x)).then_some(rows.trim)
}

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

    if v < v_join - 4 - pad || z > hood_outer + 8 + pad || z < z_slope.min(DORMER_SILL_Z - 3) - pad
    {
        return None;
    }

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

    if du >= DORMER_OPEN_HALF_W - pad
        && du <= DORMER_OPEN_HALF_W + 3 + pad
        && v <= DORMER_FACE_V + 1 + pad
        && z >= z_slope - 1 - pad
        && z < hood_inner
    {
        return Some(rows.lead_batten);
    }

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
    if z < ROOF_RIDGE_Z + 6 + pad {
        return Some(rows.lead_batten);
    }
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

    let in_transept_x = (x - CROSSING_MID_X).abs() <= TRANSEPT_PARAPET_HALF_W;
    if (WEST_MASSIF_END_X - 8..CHOIR_END_X).contains(&x) && !in_transept_x {
        if v >= ROOF_HALF_SPAN - 2 - pad && v < 140 + pad && z < WALL_PLATE_Z + 4 + pad {
            return Some(rows.lead_batten);
        }
        if v >= 139 - pad && v < ROOF_PARAPET_HALF_W + pad && z < WALL_PLATE_Z + 14 + pad {
            return Some(if z >= WALL_PLATE_Z + 11 {
                rows.trim
            } else if pad == 0 {
                ashlar_skin_at(x, y, z, ROOF_PARAPET_HALF_W - 1 - v, false, rows)
            } else {
                rows.ashlar
            });
        }
    }

    let ux = (x - CROSSING_MID_X).abs();
    let ay = y.abs();
    if (ROOF_HALF_SPAN..TRANSEPT_INNER_Y + 16).contains(&ay) {
        if ux >= TRANSEPT_HALF_SPAN - 2 - pad && ux < 160 + pad && z < WALL_PLATE_Z + 4 + pad {
            return Some(rows.lead_batten);
        }
        if ux >= 159 - pad && ux < TRANSEPT_PARAPET_HALF_W + pad && z < WALL_PLATE_Z + 14 + pad {
            return Some(if z >= WALL_PLATE_Z + 11 {
                rows.trim
            } else if pad == 0 {
                ashlar_skin_at(x, y, z, TRANSEPT_PARAPET_HALF_W - 1 - ux, false, rows)
            } else {
                rows.ashlar
            });
        }
    }

    if x >= APSE_CX {
        let r = two_r / 2;
        if r >= ROOF_HALF_SPAN - 2 - pad && r < 140 + pad && z < WALL_PLATE_Z + 4 + pad {
            return Some(rows.lead_batten);
        }
        if r >= 139 - pad && r < ROOF_PARAPET_HALF_W + pad && z < WALL_PLATE_Z + 14 + pad {
            return Some(if z >= WALL_PLATE_Z + 11 {
                rows.trim
            } else if pad == 0 {
                ashlar_skin_at(x, y, z, ROOF_PARAPET_HALF_W - 1 - r, false, rows)
            } else {
                rows.ashlar
            });
        }
    }

    None
}

/// Evaluates all `55 deg` metallic weathered-lead roof tables, raised batten seams, ornate
/// ridge cresting, parapet gutters, end-wall gables with recessed quatrefoil oculus and
/// ridge-apex statue, and shaft-lit attic dormer lucarnes at `(x, y, z)`.
pub fn roof_at(
    x: i32,
    y: i32,
    tdy: i32,
    two_r: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if z < WALL_PLATE_Z - 4 - pad || z > WEST_GABLE_STATUE_TOP_Z + pad {
        return None;
    }

    // Standing stone statue crowning the ridge apex of the West Nave Gable (`z in [867, 910]`):
    if let Some(m) = west_gable_apex_statue_at(x, y, z, pad, rows) {
        return Some(m);
    }
    if z > ROOF_CREST_TOP_Z + pad {
        return None;
    }

    let v = tdy.abs() / 2;
    let ux = (x - CROSSING_MID_X).abs();
    let ay = y.abs();

    // 1. West Gable wall sealing the west end of the Nave roof (`x in [156, 164)`) between
    // the twin West Towers (`|y| <= 133`), carrying coursed Lutetian limestone raking coping
    // and the deeply recessed 4-lobed quatrefoil oculus (`(y = 0, z = 762)`, Photo `04`).
    if (ATTIC_X_START - 8 - pad..ATTIC_X_START).contains(&x) && v <= ROOF_HALF_SPAN + pad {
        let top = roof_slope_z(v) + 3 + pad;
        if z >= WALL_PLATE_Z - pad && z <= top {
            if z >= top - 3 {
                return Some(rows.lead_batten);
            }
            if z >= top - 6 {
                return Some(rows.trim);
            }
            let depth = (x - (ATTIC_X_START - 8)).max(0);
            if let Some(m) =
                quatrefoil_oculus_at(y, z - WEST_GABLE_OCULUS_Z, (10, 10), (depth, 6), pad, rows)
            {
                return Some(m);
            }
            return Some(if pad == 0 {
                ashlar_skin_at(x, y, z, depth, z >= top - 8, rows)
            } else {
                rows.ashlar
            });
        }
    }

    // 2. North and South Transept inner attic gables (`|y| in [504, 520)`).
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

    // 3. Projecting attic dormer lucarnes along Nave and Choir slopes.
    if (ATTIC_X_START..ATTIC_X_END).contains(&x)
        && let Some(m) = dormer_housing_at(x, v, z, pad, rows)
    {
        return Some(m);
    }

    // 4. Ornate pierced lead ridge cresting (*faitage*) along Nave/Choir and Transept ridges.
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
        if pad == 0 && !is_transept && x < CHOIR_END_X && in_dormer_aperture(x, v, z) {
            return None;
        }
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
