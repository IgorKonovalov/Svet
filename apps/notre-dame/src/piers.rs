//! Monocylindrical limestone piers, carved foliate bell capitals, abaci, pointed Gothic
//! arcade arches and double-aisle / ambulatory ceiling vaults (`Plan 0177 Phase 2`).

use crate::Rows;
use crate::plan::{
    APSE_CX, APSE_CY, ARCADE_CROWN_Z, ARCADE_SPRING_Z, CHAPEL_WALL_A_HI, CHOIR_END_X,
    CHOIR_START_X, CROSSING_END_X, CROSSING_START_X, GROUND_STORY_TOP_Z, INNER_AISLE_A_HI,
    INTER_ARCADE_A_HI, MAIN_ARCADE_A_HI, MAIN_ARCADE_A_LO, OUTER_AISLE_A_HI, PIER_XS, WEST_INNER_X,
    WEST_MASSIF_END_X,
};
use crate::tribunes::{ELEVATION_WALL_A_LO, engaged_colonnettes_at};
use svet_world::{AIR, MaterialId};

/// Six monocylindrical Apse hemicycle piers (`(two_x, two_y)` in half-voxels at `two_r = 268`,
/// framing `7` narrow pointed apse arcade bays around the eastern sanctuary hemicycle).
pub const APSE_MAIN_PIERS: [[i32; 2]; 6] = [
    [4321, -192],
    [4442, -123],
    [4511, -2],
    [4511, 136],
    [4442, 257],
    [4321, 326],
];

/// Ten monocylindrical intermediate Ambulatory piers (`(two_x, two_y)` in half-voxels at
/// `two_r = 504`, dividing the inner and outer eastern ambulatories).
pub const APSE_INTER_PIERS: [[i32; 2]; 10] = [
    [4331, -431],
    [4481, -382],
    [4608, -289],
    [4701, -162],
    [4750, -12],
    [4750, 146],
    [4701, 296],
    [4608, 423],
    [4481, 516],
    [4331, 565],
];

/// Evaluates a single monocylindrical Gothic pier centered at half-voxel `center_two` with
/// `[r_shaft_two, r_box_two]` (`[24, 27]` = `1.20 m` shaft on main piers, `[20, 23]` = `1.00 m`
/// on intermediate aisle piers) at `pos = [two_x, two_y, z]`.
#[inline]
pub fn pier_column_at(
    pos: [i32; 3],
    center_two: [i32; 2],
    radii_two: [i32; 2],
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let [two_x, two_y, z] = pos;
    let [r_shaft_two, r_box_two] = radii_two;
    if !(0..ARCADE_SPRING_Z + pad).contains(&z) {
        return None;
    }
    let dx = (two_x - center_two[0]).abs();
    let dy = (two_y - center_two[1]).abs();
    let p2 = 2 * pad;
    let box_r = r_box_two + p2;
    if dx > box_r || dy > box_r {
        return None;
    }
    // Molded square/octagonal plinth (`z in 0..20`).
    if z < 16 {
        if dx + dy <= box_r + box_r / 2 + 4 {
            return Some(rows.plinth);
        }
        return None;
    }
    if z < 22 {
        let collar = r_shaft_two + 2 + p2;
        if dx * dx + dy * dy <= collar * collar {
            return Some(rows.trim);
        }
        return None;
    }
    // Smooth circular Lutetian limestone drum (`z in 22..152`), dressed in pale creamy-blonde
    // pierre de Lutece on its exposed cylindrical skin while keeping buried core `rows.ashlar`.
    if z < 152 {
        let r = r_shaft_two + p2;
        let d2 = dx * dx + dy * dy;
        if d2 <= r * r {
            let core_r = (r_shaft_two - 3).max(1);
            if pad == 0 && d2 > core_r * core_r {
                return Some(rows.ashlar_pale);
            }
            return Some(rows.ashlar);
        }
        return None;
    }
    // Carved flaring Gothic foliate bell capital (`z in 152..168`) + square abacus (`168..176`),
    // with shielded `2050 K` `nd-uplight-amber` pucks recessed behind the front abacus lip
    // (`z == 175`) firing upward along the engaged colonnette channels (`Plan 0224 Phase 3`).
    if z < 168 {
        let flare = ((z - 152) * (r_box_two - r_shaft_two)) / 16;
        let r = r_shaft_two + flare + p2;
        if dx * dx + dy * dy <= r * r {
            return Some(rows.trim);
        }
        return None;
    }
    if pad == 0
        && r_shaft_two == 24
        && z == ARCADE_SPRING_Z - 1
        && (6..=9).contains(&dx)
        && (22..=25).contains(&dy)
    {
        return Some(rows.uplight_amber);
    }
    Some(rows.trim)
}

/// Pointed two-centered Gothic arcade intrados height between adjacent pier stations.
#[inline]
pub fn pointed_arcade_z(u: i32, half_clear: i32, spring_z: i32, crown_z: i32) -> i32 {
    let rise = crown_z - spring_z;
    let t = (u.clamp(0, half_clear) * 256) / half_clear.max(1);
    crown_z - ((t * (256 + t)) * rise) / (256 * 512)
}

/// Finds `(x_lo, x_hi)` of the longitudinal arcade span containing `x` across West Massif,
/// Nave or Choir (`None` inside the open `280`-voxel Transept crossing `1,276..1,556`).
#[inline]
pub fn arcade_span_at_x(x: i32) -> Option<(i32, i32)> {
    if (WEST_INNER_X..156).contains(&x) {
        return Some((WEST_INNER_X, 156));
    }
    for w in PIER_XS.windows(2) {
        if w[0] == CROSSING_START_X && w[1] == CROSSING_END_X {
            continue;
        }
        if x >= w[0] && x < w[1] {
            return Some((w[0], w[1]));
        }
    }
    None
}

/// Evaluates straight Nave, West-Massif and Choir main arcade (`240 <= a < 296`), intermediate
/// aisle arcade (`480 <= a < 528`), Crossing compound piers, and inner/outer aisle ceilings
/// across `z in [0, GROUND_STORY_TOP_Z + pad)`.
pub fn straight_piers_and_aisles_at(
    x: i32,
    tdy: i32,
    a: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let top_z = GROUND_STORY_TOP_Z + pad;
    if z < 0 || z >= top_z || !(WEST_INNER_X..CHOIR_END_X).contains(&x) {
        return None;
    }
    let two_x = 2 * x;
    let sign = if tdy >= 0 { 1 } else { -1 };
    let p2 = 2 * pad;

    // Continuous 3-shaft engaged colonnettes (`z in [176, 236)`) rising from every pier capital
    // abacus across the `a in [240, 246)` relief zone ahead of the spandrel wall.
    if z >= ARCADE_SPRING_Z
        && let Some(m) = engaged_colonnettes_at(x, a, z, pad, rows)
    {
        return Some(m);
    }

    // Four clustered Crossing Piers at `x = 1,276` and `x = 1,556`, `two_dy = ±268`, keeping
    // `a >= 240` so the `240`-voxel (`12.00 m`) clear Nave/Choir span stays unbroken.
    for cx in [CROSSING_START_X, CROSSING_END_X] {
        let dx = (x - cx).abs();
        if dx <= 16 + pad && a >= MAIN_ARCADE_A_LO - p2 && a < MAIN_ARCADE_A_HI + 8 + p2 {
            if z < 20 {
                return Some(rows.plinth);
            }
            if pad == 0
                && z == ARCADE_SPRING_Z - 1
                && (3..=4).contains(&dx)
                && (242..246).contains(&a)
            {
                return Some(rows.uplight_amber);
            }
            if (152..176).contains(&z) || dx >= 13 || a < MAIN_ARCADE_A_LO + 4 {
                return Some(rows.trim);
            }
            return Some(rows.ashlar);
        }
    }

    // Main arcade pier & 3-order stepped pointed archivolt zone (`240 <= a < 296`).
    if a >= MAIN_ARCADE_A_LO - p2 && a < MAIN_ARCADE_A_HI + p2 {
        for &px in &PIER_XS {
            if (x - px).abs() <= 16 + pad
                && let Some(m) =
                    pier_column_at([two_x, tdy, z], [2 * px, sign * 268], [24, 27], pad, rows)
            {
                return Some(m);
            }
        }
        if let Some((x_lo, x_hi)) = arcade_span_at_x(x) {
            let mid = (x_lo + x_hi) / 2;
            let u = (x - mid).abs();
            let half_clear = ((x_hi - x_lo) / 2 - 13).max(16);
            let base_arch_z =
                pointed_arcade_z(u, half_clear, ARCADE_SPRING_Z, ARCADE_CROWN_Z) - pad;
            // Relief zone (`240 <= a < 246`): projecting outer hood-mold arch label + gallery
            // floor stringcourse at `a >= 244`, recessed `AIR` elsewhere so the 3 engaged
            // colonnettes stand proud across `z = 176..486`.
            if a < ELEVATION_WALL_A_LO - p2 {
                if a >= MAIN_ARCADE_A_LO + 4 - p2 {
                    let hood_z = base_arch_z + 10;
                    if (hood_z..hood_z + 5).contains(&z) || z >= GROUND_STORY_TOP_Z - 4 {
                        return Some(rows.trim);
                    }
                }
                return Some(AIR);
            }
            // Three concentric stepped Gothic archivolt orders across `a in [246, 296)`:
            if (CHOIR_START_X..CHOIR_END_X).contains(&x)
                && let Some(m) = crate::sanctuary::choir_screen_at(x, a, z, pad, rows)
            {
                return Some(m);
            }
            let order_step = if (258..278).contains(&a) {
                0
            } else if (250..286).contains(&a) {
                5
            } else {
                10
            };
            let arch_z = base_arch_z + order_step;
            if z >= arch_z {
                if pad == 0 && order_step > 0 && z == arch_z + 5 {
                    return Some(rows.soffit_patina);
                }
                if z < arch_z + 6 || z >= GROUND_STORY_TOP_Z - 4 {
                    return Some(rows.trim);
                }
                return Some(rows.ashlar);
            }
        }
        return Some(AIR);
    }

    // Intermediate double-aisle pier & pointed arch zone (`480 <= a < 528`), east of West Towers.
    if x >= WEST_MASSIF_END_X && a >= INNER_AISLE_A_HI - p2 && a < INTER_ARCADE_A_HI + p2 {
        for &px in &PIER_XS[1..] {
            if (x - px).abs() <= 14 + pad
                && let Some(m) =
                    pier_column_at([two_x, tdy, z], [2 * px, sign * 504], [20, 23], pad, rows)
            {
                return Some(m);
            }
        }
        if let Some((x_lo, x_hi)) = arcade_span_at_x(x) {
            let mid = (x_lo + x_hi) / 2;
            let u = (x - mid).abs();
            let half_clear = ((x_hi - x_lo) / 2 - 11).max(16);
            let arch_z = pointed_arcade_z(u, half_clear, ARCADE_SPRING_Z, ARCADE_CROWN_Z - 6) - pad;
            if z >= arch_z {
                return Some(if z < arch_z + 6 || z >= GROUND_STORY_TOP_Z - 4 {
                    rows.trim
                } else {
                    rows.ashlar
                });
            }
        }
        return Some(AIR);
    }

    // Transverse pointed aisle arches entering the Transept at `x = 1,276` and `x = 1,556`,
    // plus inner-aisle (`296..480`) and outer-aisle (`528..712`) groin-vaulted ceilings.
    if x >= WEST_MASSIF_END_X
        && !(CROSSING_START_X..CROSSING_END_X).contains(&x)
        && ((MAIN_ARCADE_A_HI..INNER_AISLE_A_HI).contains(&a)
            || (INTER_ARCADE_A_HI..OUTER_AISLE_A_HI).contains(&a))
    {
        let in_inner = a < INNER_AISLE_A_HI;
        let a_mid = if in_inner {
            (MAIN_ARCADE_A_HI + INNER_AISLE_A_HI) / 2
        } else {
            (INTER_ARCADE_A_HI + OUTER_AISLE_A_HI) / 2
        };
        let va = (a - a_mid).abs() / 2;
        let span = arcade_span_at_x(x).unwrap_or((CHOIR_START_X, CHOIR_START_X + 114));
        let vx = (x - (span.0 + span.1) / 2).abs();
        let drop = (va * va) / 180 + (vx * vx) / 260;
        let intrados = (if in_inner { 222 } else { 218 }) - drop.min(14);
        if z >= intrados - pad {
            if z < intrados + 4 && ((va - vx).abs() <= 3 || vx >= (span.1 - span.0) / 2 - 4) {
                return Some(rows.trim);
            }
            return Some(if z >= GROUND_STORY_TOP_Z - 4 {
                rows.trim
            } else {
                rows.ashlar
            });
        }
        return Some(AIR);
    }

    None
}

/// Evaluates the semicircular eastern Apse hemicycle piers, pointed hemicycle arches and
/// double-ambulatory piers/vaults (`x >= APSE_CX`, `two_r < CHAPEL_WALL_A_HI`).
pub fn apse_piers_and_ambulatory_at(
    x: i32,
    y: i32,
    two_r: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let top_z = GROUND_STORY_TOP_Z + pad;
    if x < APSE_CX || z < 0 || z >= top_z || two_r >= CHAPEL_WALL_A_HI + 2 * pad {
        return None;
    }
    let two_x = 2 * x;
    let two_y = 2 * y - (2 * APSE_CY - 1) + (2 * APSE_CY - 1);
    let p2 = 2 * pad;

    // Inner Apse hemicycle (`240 <= two_r < 296`): 6 monocylindrical piers + pointed arcade ring.
    if two_r >= MAIN_ARCADE_A_LO - p2 && two_r < MAIN_ARCADE_A_HI + p2 {
        let mut min_dist2 = i32::MAX;
        for center in APSE_MAIN_PIERS {
            let dx = two_x - center[0];
            let dy = two_y - center[1];
            min_dist2 = min_dist2.min(dx * dx + dy * dy);
            if let Some(m) = pier_column_at([two_x, two_y, z], center, [24, 27], pad, rows) {
                return Some(m);
            }
        }
        // Chord distance to nearest hemicycle pier drives the pointed hemicycle arch intrados.
        let dist = (min_dist2.max(0) as u32).isqrt() as i32 / 2;
        let u = (34 - dist).clamp(0, 24);
        let arch_z = pointed_arcade_z(u, 24, ARCADE_SPRING_Z, ARCADE_CROWN_Z - 2) - pad;
        if z >= arch_z {
            return Some(if z < arch_z + 8 || z >= GROUND_STORY_TOP_Z - 4 {
                rows.trim
            } else {
                rows.ashlar
            });
        }
        return Some(AIR);
    }

    // Intermediate Ambulatory pier & pointed arch ring (`480 <= two_r < 528`).
    if two_r >= INNER_AISLE_A_HI - p2 && two_r < INTER_ARCADE_A_HI + p2 {
        let mut min_dist2 = i32::MAX;
        for center in APSE_INTER_PIERS {
            let dx = two_x - center[0];
            let dy = two_y - center[1];
            min_dist2 = min_dist2.min(dx * dx + dy * dy);
            if let Some(m) = pier_column_at([two_x, two_y, z], center, [20, 23], pad, rows) {
                return Some(m);
            }
        }
        let dist = (min_dist2.max(0) as u32).isqrt() as i32 / 2;
        let u = (39 - dist).clamp(0, 28);
        let arch_z = pointed_arcade_z(u, 28, ARCADE_SPRING_Z, ARCADE_CROWN_Z - 6) - pad;
        if z >= arch_z {
            return Some(if z < arch_z + 6 || z >= GROUND_STORY_TOP_Z - 4 {
                rows.trim
            } else {
                rows.ashlar
            });
        }
        return Some(AIR);
    }

    // Inner (`296..480`) and Outer (`528..712`) curved Ambulatory groin-vaulted ceilings.
    if (MAIN_ARCADE_A_HI..INNER_AISLE_A_HI).contains(&two_r)
        || (INTER_ARCADE_A_HI..OUTER_AISLE_A_HI).contains(&two_r)
    {
        let in_inner = two_r < INNER_AISLE_A_HI;
        let r_mid = if in_inner {
            (MAIN_ARCADE_A_HI + INNER_AISLE_A_HI) / 2
        } else {
            (INTER_ARCADE_A_HI + OUTER_AISLE_A_HI) / 2
        };
        let vr = (two_r - r_mid).abs() / 2;
        let intrados = (if in_inner { 222 } else { 218 }) - ((vr * vr) / 160).min(12);
        if z >= intrados - pad {
            return Some(if z < intrados + 4 || z >= GROUND_STORY_TOP_Z - 4 {
                rows.trim
            } else {
                rows.ashlar
            });
        }
        return Some(AIR);
    }

    None
}
