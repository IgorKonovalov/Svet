//! Vaulted tribune galleries, high clerestory walls and unbroken `33.0 m` (`z = 660`)
//! sexpartite limestone rib vaults across the Nave, Crossing, Transepts, Choir and Apse
//! hemicycle (`ADR-0132`, `Plan 0177 Phase 3`).
//!
//! Every interior `(x, y)` column inside the vaulted cross-footprint evaluates a continuous
//! single-valued integer `vault_intrados_z(x, y)` (`488..=660`) backed by at least `15`
//! consecutive solid stone voxels (`vault_intrados_z ..= vault_extrados_z`), guaranteeing
//! zero vertical sky leaks through any vault web at both `5 cm` and clip levels `1..3`.

use crate::Rows;
use crate::glass::{LANCET_GRID_H, LANCET_GRID_W, lancet_glass_at};
use crate::piers::{APSE_INTER_PIERS, APSE_MAIN_PIERS, arcade_span_at_x, pointed_arcade_z};
use crate::plan::{
    APSE_CX, APSE_CY, CHOIR_END_X, CROSSING_END_X, CROSSING_MID_X, CROSSING_START_X,
    GROUND_STORY_TOP_Z, INNER_AISLE_A_HI, INTER_ARCADE_A_HI, MAIN_ARCADE_A_HI, MAIN_ARCADE_A_LO,
    PIER_XS, TRANSEPT_INNER_Y, VAULT_CROWN_Z, WEST_INNER_X, WEST_MASSIF_END_X,
};
use crate::tracery::clerestory_window_at;
use svet_world::{AIR, MaterialId};

/// Walkable stone floor datum of the vaulted tribune galleries (`z = 236`, `11.80 m`).
pub const TRIBUNE_FLOOR_Z: i32 = GROUND_STORY_TOP_Z;
/// Top of the stone tribune roof terrace above the inner aisles and inner ambulatory (`21.40 m`).
pub const TRIBUNE_ROOF_TOP_Z: i32 = 428;
/// Top parapet cornice of the high clerestory walls and vault extrados cap (`33.80 m`).
pub const HIGH_EXTRADO_TOP_Z: i32 = 676;

/// Sexpartite double-bay definitions `(x_start, x_mid, x_end)` across West Massif, Nave and Choir.
const SEXPARTITE_UNITS: [(i32, i32, i32); 7] = [
    (40, 156, 296),     // West Organ double-bay (Bays 0..=1)
    (296, 436, 576),    // Nave sexpartite unit 1 (Bays 2..=3)
    (576, 716, 856),    // Nave sexpartite unit 2 (Bays 4..=5)
    (856, 996, 1136),   // Nave sexpartite unit 3 (Bays 6..=7)
    (1136, 1206, 1276), // East Nave quadripartite bay (Bay 8)
    (1556, 1670, 1784), // Choir sexpartite unit 1 (Bays 10..=11)
    (1784, 1898, 2012), // Choir sexpartite unit 2 (Bays 12..=13)
];

#[inline]
fn pointed_arch_profile(v: i32, half_span: i32, spring_z: i32, crown_z: i32) -> i32 {
    let vc = v.clamp(0, half_span);
    let rise = crown_z - spring_z;
    crown_z - ((vc * (half_span + vc)) * rise) / (half_span * 2 * half_span).max(1)
}

/// Computes `(vault_web_intrados_z, on_stone_rib)` for the high `33 m` (`z = 660`) vaults over
/// the straight Nave, West Organ bay, Crossing/Transepts and straight Choir (`x in [40, 2,126)`).
fn straight_high_vault_surface(x: i32, y: i32, tdy: i32) -> Option<(i32, bool)> {
    let a = tdy.abs();
    let v = a / 2; // 0..=124 voxels from liturgical centerline
    let in_crossing_x = (CROSSING_START_X..CROSSING_END_X).contains(&x);

    // 1. Crossing & North/South Transept arms (`x in [1,276, 1,556)`, `|y| < 504`).
    if in_crossing_x && y.abs() < TRANSEPT_INNER_Y {
        let ux = (x - CROSSING_MID_X).abs(); // 0..=140
        let ay = y.abs();
        // Transept barrel with lateral lunettes along `y`, keeping `z >= 624` near the
        // North/South Transept Rose walls (`ay >= 436`) so the `258`-voxel circular Roses
        // shine unobstructed into the vaulted Transept arms:
        let tr_bay_u = ((ay - 120).max(0) % 128 - 64).abs();
        let tr_wall_spring = if ay <= 120 {
            488
        } else if ay >= 436 {
            624
        } else {
            612 - ((tr_bay_u * tr_bay_u * 120) / (64 * 64))
        };
        let tr_z = pointed_arch_profile(ux, 140, tr_wall_spring, VAULT_CROWN_Z);

        if a < MAIN_ARCADE_A_LO + 16 {
            // Central Crossing groin intersection (`14 m x 12 m`): max of Nave and Transept arches!
            let nave_z = pointed_arch_profile(v, 120, 488, VAULT_CROWN_Z);
            let web_z = nave_z.max(tr_z);
            let diag = (ux * 120 - v * 140).abs() <= 4 * 140;
            let border = ux >= 134 || (v >= 116 && ay >= 116);
            let boss = ux * ux + v * v <= 10 * 10;
            return Some((web_z, diag || border || boss));
        }
        // North and South Transept arm vaults (`120 <= |y| < 504`):
        let on_trans = (ay - 248).abs() <= 4 || (ay - 376).abs() <= 4 || ay >= TRANSEPT_INNER_Y - 6;
        let diag_1 = (((ay - 184).abs()) * 140 - ux * 64).abs() <= 4 * 140;
        let diag_2 = (((ay - 312).abs()) * 140 - ux * 64).abs() <= 4 * 140;
        let diag_3 = (((ay - 440).abs()) * 140 - ux * 64).abs() <= 4 * 140;
        return Some((tr_z, on_trans || diag_1 || diag_2 || diag_3));
    }

    // 2. Straight West Organ bay, 7-bay Nave, and 5-bay Choir (`a < 262` in Bay 0 rose embrasure,
    // `a < 252` elsewhere).
    let max_a = if x < 98 {
        MAIN_ARCADE_A_LO + 24
    } else {
        MAIN_ARCADE_A_LO + 12
    };
    if !(WEST_INNER_X..CHOIR_END_X).contains(&x) || a >= max_a {
        return None;
    }

    let (bay_lo, bay_hi) = arcade_span_at_x(x).unwrap_or((2012, 2126));
    let bay_mid = (bay_lo + bay_hi) / 2;
    let half_bay = ((bay_hi - bay_lo) / 2).max(1);
    let u_bay = (x - bay_mid).abs();
    // Lateral severy lunette arches up to `z = 616` over each clerestory window (`u_bay = 0`)
    // and springs down to `z = 488` on pier shafts (`u_bay = half_bay`); immediately behind the
    // `258`-voxel West Rose (`x < 98`) the rose embrasure arch stays at `z = 624` so the entire
    // `12.9 m` circular rose window is unclipped while maintaining full vertical roof closure.
    let wall_spring = if x < 98 {
        624
    } else {
        616 - ((u_bay * u_bay * 128) / (half_bay * half_bay))
    };
    let web_z = pointed_arch_profile(v, 120, wall_spring, VAULT_CROWN_Z);

    // Sexpartite rib network: main transverse ribs, intermediate transverse rib, and diagonal
    // groin ribs crossing at the double-bay keystone boss `(x_mid, centerline_y, 660)`.
    let mut on_rib = u_bay >= half_bay - 4 || (x - WEST_INNER_X) <= 5;
    for (x0, xm, x1) in SEXPARTITE_UNITS {
        if x >= x0 && x <= x1 {
            let half_d = ((x1 - x0) / 2).max(1);
            let dx = (x - xm).abs();
            // Intermediate sexpartite transverse rib at `xm`:
            on_rib |= dx <= 3;
            // Diagonal groin ribs from `(x0, ±120)` and `(x1, ±120)` meeting at `(xm, 0)`:
            on_rib |= (dx * 120 - v * half_d).abs() <= 4 * half_d;
            // Carved circular keystone boss at `(xm, 0)`:
            on_rib |= dx * dx + v * v <= 9 * 9;
            break;
        }
    }
    if (2012..2126).contains(&x) {
        let xm = (2012 + 2126) / 2;
        let dx = (x - xm).abs();
        on_rib |= (dx * 120 - v * 57).abs() <= 4 * 57 || (dx * dx + v * v <= 8 * 8);
    }

    Some((web_z, on_rib))
}

/// Evaluates the semicircular eastern Apse hemicycle vault (`x >= APSE_CX`, `two_r < 252`),
/// radiating `7` Gothic ribs from the keystone `(APSE_CX, APSE_CY, 660)` to the hemicycle piers.
fn apse_high_vault_surface(x: i32, y: i32, two_r: i32) -> Option<(i32, bool)> {
    if x < APSE_CX || two_r >= MAIN_ARCADE_A_LO + 12 {
        return None;
    }
    let vr = two_r / 2; // 0..=125
    let two_x = 2 * x;
    let two_y = 2 * y;
    let mut min_pier_d2 = i32::MAX;
    for p in APSE_MAIN_PIERS {
        let dx = two_x - p[0];
        let dy = two_y - p[1];
        min_pier_d2 = min_pier_d2.min(dx * dx + dy * dy);
    }
    let dist_to_pier = ((min_pier_d2.max(0) as u32).isqrt() as i32) / 2;
    // Lunettes arch up to `z = 612` between hemicycle piers and drop to `z = 488` on pier shafts.
    let u = (34 - dist_to_pier).clamp(0, 34);
    let wall_spring = 612 - ((u * u * 124) / (34 * 34));
    let web_z = pointed_arch_profile(vr, 120, wall_spring, VAULT_CROWN_Z);

    // Radiating hemicycle ribs from `(2 * APSE_CX, 2 * APSE_CY - 1)` to each `APSE_MAIN_PIERS`.
    let rx = two_x - 2 * APSE_CX;
    let ry = two_y - (2 * APSE_CY - 1);
    let mut on_rib = rx <= 8 || (rx * rx + ry * ry <= 18 * 18);
    for p in APSE_MAIN_PIERS {
        let px = p[0] - 2 * APSE_CX;
        let py = p[1] - (2 * APSE_CY - 1);
        // Perpendicular distance to radial line `(px, py)` (`|(rx, ry) x (px, py)| / 268 <= 7`).
        let cross = (rx * py - ry * px).abs();
        if rx * px + ry * py >= 0 && cross <= 7 * 268 {
            on_rib = true;
            break;
        }
    }

    Some((web_z, on_rib))
}

/// Evaluates vaulted tribune galleries (`z in [236, 428)`), high clerestory walls + bar
/// tracery (`z in [428, 676)`), and the unbroken `33.0 m` (`z = 660`) sexpartite rib vaults.
pub fn upper_vessel_and_vaults_at(
    x: i32,
    y: i32,
    tdy: i32,
    two_r: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if z < TRIBUNE_FLOOR_Z || z > HIGH_EXTRADO_TOP_Z + pad {
        return None;
    }
    let a = tdy.abs();
    let p2 = 2 * pad;

    // 1. Unbroken `33 m` (`z = 660`) high sexpartite rib vaults across Nave, Crossing, Transepts,
    // Choir and Apse hemicycle.
    let high_surface = if x < CHOIR_END_X {
        straight_high_vault_surface(x, y, tdy)
    } else {
        apse_high_vault_surface(x, y, two_r)
    };
    if let Some((web_z, on_rib)) = high_surface {
        let rib_soffit = if on_rib { web_z - 6 } else { web_z } - pad;
        let extrados = (web_z + 15 + pad).min(HIGH_EXTRADO_TOP_Z - 1 + pad);
        if z >= rib_soffit && z <= extrados {
            if z >= extrados - 3 {
                return Some(rows.plinth);
            }
            if on_rib && z < web_z + 2 {
                return Some(rows.trim);
            }
            return Some(rows.ashlar);
        }
    }

    // 2. Straight Nave & Choir Tribune Galleries (`236..428`) and High Clerestory Walls (`240 <= a < 288`).
    if (WEST_MASSIF_END_X..CHOIR_END_X).contains(&x)
        && !(CROSSING_START_X..CROSSING_END_X).contains(&x)
        && let Some(m) = straight_tribune_and_clerestory_at(x, a, z, pad, p2, rows)
    {
        return Some(m);
    }

    // 3. West Organ Bay high clerestory walls (`x in [156, 296)`, between West Towers and Nave).
    if (156..WEST_MASSIF_END_X).contains(&x)
        && a >= MAIN_ARCADE_A_LO - p2
        && a < MAIN_ARCADE_A_HI + p2
        && z >= TRIBUNE_ROOF_TOP_Z
        && z < HIGH_EXTRADO_TOP_Z + pad
    {
        return Some(if z >= HIGH_EXTRADO_TOP_Z - 5 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    // 4. Transept East and West high clerestory & tribune walls (`x in [1,252..1,276]` and `[1,556..1,580]`).
    if y.abs() >= MAIN_ARCADE_A_HI / 2
        && y.abs() < TRANSEPT_INNER_Y + pad
        && ((CROSSING_START_X - 24 - pad..CROSSING_START_X + pad).contains(&x)
            || (CROSSING_END_X - pad..CROSSING_END_X + 24 + pad).contains(&x))
    {
        return transept_flank_wall_at(x, y, z, pad, rows);
    }

    // 5. Semicircular Apse Tribune Gallery & High Hemicycle Clerestory (`x >= APSE_CX`).
    if x >= APSE_CX {
        return apse_tribune_and_clerestory_at(x, y, two_r, z, pad, p2, rows);
    }

    None
}

fn straight_tribune_and_clerestory_at(
    x: i32,
    a: i32,
    z: i32,
    pad: i32,
    p2: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let span = arcade_span_at_x(x)?;
    let mid = (span.0 + span.1) / 2;
    let bay_len = span.1 - span.0;
    let u_signed = x - mid;
    let u = u_signed.abs();
    let near_pier = PIER_XS.iter().any(|&px| (x - px).abs() <= 14 + pad);

    // Inner nave elevation wall (`240 <= a < 288`): Tribune arcade (`236..376`), Triforium
    // (`376..432`), and High Clerestory double-lancet + rose oculus tracery (`432..676`).
    if a >= MAIN_ARCADE_A_LO - p2 && a < MAIN_ARCADE_A_HI - 8 + p2 {
        if z < 372 {
            // Tribune parapet balustrade (`236..254`) + triplet/doublet pointed tribune openings!
            if !near_pier && u < bay_len / 2 - 14 {
                if z < 252 + pad {
                    return Some(rows.trim);
                }
                // Central slender colonnette mullion (`u <= 3`) dividing twin pointed tribune bays:
                if u <= 3 + pad && z < 352 {
                    return Some(rows.trim);
                }
                let sub_half = ((bay_len / 2 - 16) / 2).max(8);
                let su = (u - (sub_half + 3)).abs();
                let arch_z = pointed_arcade_z(su, sub_half, 326, 356) - pad;
                if z < arch_z {
                    return Some(AIR);
                }
                if z < arch_z + 6 {
                    return Some(rows.trim);
                }
            }
            return Some(if near_pier && a < MAIN_ARCADE_A_LO + 6 {
                rows.trim
            } else {
                rows.ashlar
            });
        }
        if z < 436 {
            // Triforium band (`372..436`) with molded `rows.trim` stringcourses and rosette moldings.
            if (372..378).contains(&z) || (430..436).contains(&z) {
                return Some(rows.trim);
            }
            let r2 = u * u + (z - 404) * (z - 404);
            if !near_pier && (14 * 14..=20 * 20).contains(&r2) {
                return Some(rows.trim);
            }
            return Some(rows.ashlar);
        }
        // High Clerestory (`436..676`): open double-lancet + oculus bar tracery!
        if !near_pier {
            let win_half = if bay_len >= 130 { 38 } else { 28 };
            let depth = (a - MAIN_ARCADE_A_LO) / 2;
            if let Some(m) = clerestory_window_at(u_signed, z, win_half, depth, 20, pad, rows) {
                return Some(m);
            }
        }
        return Some(if z >= HIGH_EXTRADO_TOP_Z - 6 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    // Vaulted Tribune Gallery interior & stone roof (`288 <= a < 480`, `z in [236, 428)`).
    if (MAIN_ARCADE_A_HI - 8..INNER_AISLE_A_HI).contains(&a) && z < TRIBUNE_ROOF_TOP_Z + pad {
        let va = (a - (MAIN_ARCADE_A_HI + INNER_AISLE_A_HI) / 2).abs() / 2;
        let drop = (va * va) / 170 + (u * u) / 260;
        let intrados = 408 - drop.min(18);
        if z >= intrados - pad {
            if z >= TRIBUNE_ROOF_TOP_Z - 4 {
                return Some(rows.plinth);
            }
            if z < intrados + 4 && ((va - u).abs() <= 3 || near_pier) {
                return Some(rows.trim);
            }
            return Some(rows.ashlar);
        }
        return Some(AIR);
    }

    // Outer Tribune Exterior Wall (`480 <= a < 528`, `z in [236, 428)`), with pointed exterior
    // tribune windows (`z in [272, 360)`) admitting natural side light into the tribune walk.
    if a >= INNER_AISLE_A_HI - p2 && a < INTER_ARCADE_A_HI + p2 && z < TRIBUNE_ROOF_TOP_Z + pad {
        if !near_pier && pad == 0 && (272..360).contains(&z) && u < 24 {
            if u <= 2 {
                return Some(rows.trim);
            }
            let arch_z = 360 - ((u * 18) / 24);
            if z < arch_z {
                return Some(AIR);
            }
            return Some(rows.trim);
        }
        return Some(if z >= TRIBUNE_ROOF_TOP_Z - 5 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    None
}

fn transept_flank_wall_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if z >= HIGH_EXTRADO_TOP_Z + pad {
        return None;
    }
    let ay = y.abs();
    let in_bay = (ay - 120).rem_euclid(128);
    let u_signed = in_bay - 64;
    let near_pier = !(14..=114).contains(&in_bay);
    let depth = if x < CROSSING_MID_X {
        (x - (CROSSING_START_X - 24)).clamp(0, 24)
    } else {
        ((CROSSING_END_X + 24) - x).clamp(0, 24)
    };
    if !near_pier && let Some(m) = clerestory_window_at(u_signed, z, 32, depth, 24, pad, rows) {
        return Some(m);
    }
    Some(if z >= HIGH_EXTRADO_TOP_Z - 6 || (430..436).contains(&z) {
        rows.trim
    } else {
        rows.ashlar
    })
}

fn apse_tribune_and_clerestory_at(
    x: i32,
    y: i32,
    two_r: i32,
    z: i32,
    pad: i32,
    p2: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let two_x = 2 * x;
    let two_y = 2 * y;

    // Apse inner hemicycle tribune openings & high clerestory lancets (`240 <= two_r < 288`).
    if two_r >= MAIN_ARCADE_A_LO - p2 && two_r < MAIN_ARCADE_A_HI - 8 + p2 {
        let mut min_d2 = i32::MAX;
        for p in APSE_MAIN_PIERS {
            let dx = two_x - p[0];
            let dy = two_y - p[1];
            min_d2 = min_d2.min(dx * dx + dy * dy);
        }
        let dist = ((min_d2.max(0) as u32).isqrt() as i32) / 2;
        let near_pier = dist <= 13 + pad;
        let u = (34 - dist).clamp(0, 24);
        if z < 372 && !near_pier && z >= 254 + pad {
            let arch_z = pointed_arcade_z(u, 22, 324, 354) - pad;
            if z < arch_z {
                return Some(AIR);
            }
            if z < arch_z + 5 {
                return Some(rows.trim);
            }
        }
        if !near_pier && (446..592).contains(&z) && u < 18 - pad {
            let arch_z = pointed_arcade_z(u, 18, 554, 590) - pad;
            if z < arch_z {
                let on_glass =
                    (260..=264).contains(&two_r) || (pad > 0 && (two_r - 262).abs() <= p2);
                if on_glass {
                    let u_px = ((u + 18) * i32::from(LANCET_GRID_W)) / 36;
                    let v_px = ((z - 446) * i32::from(LANCET_GRID_H)) / 146;
                    return Some(lancet_glass_at(u_px, v_px, false, rows));
                }
                return Some(AIR);
            }
            return Some(rows.trim);
        }
        return Some(if z >= HIGH_EXTRADO_TOP_Z - 6 || (430..436).contains(&z) {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    // Curved Apse Tribune Gallery vault (`288 <= two_r < 480`, `z < 428`).
    if (MAIN_ARCADE_A_HI - 8..INNER_AISLE_A_HI).contains(&two_r) && z < TRIBUNE_ROOF_TOP_Z + pad {
        let vr = (two_r - (MAIN_ARCADE_A_HI + INNER_AISLE_A_HI) / 2).abs() / 2;
        let intrados = 408 - ((vr * vr) / 160).min(14);
        if z >= intrados - pad {
            return Some(if z >= TRIBUNE_ROOF_TOP_Z - 4 {
                rows.plinth
            } else {
                rows.ashlar
            });
        }
        return Some(AIR);
    }

    // Curved Apse Tribune Outer Wall (`480 <= two_r < 528`, `z < 428`).
    if two_r >= INNER_AISLE_A_HI - p2
        && two_r < INTER_ARCADE_A_HI + p2
        && z < TRIBUNE_ROOF_TOP_Z + pad
    {
        let mut min_d2 = i32::MAX;
        for p in APSE_INTER_PIERS {
            let dx = two_x - p[0];
            let dy = two_y - p[1];
            min_d2 = min_d2.min(dx * dx + dy * dy);
        }
        let dist = ((min_d2.max(0) as u32).isqrt() as i32) / 2;
        if pad == 0 && dist > 16 && (276..354).contains(&z) {
            return Some(AIR);
        }
        return Some(if z >= TRIBUNE_ROOF_TOP_Z - 5 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    None
}
