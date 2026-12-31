//! Vaulted tribune galleries, high clerestory walls and unbroken `33.0 m` (`z = 660`)
//! sexpartite limestone rib vaults with gilded keystone bosses (`nd-gilt`) and the
//! polychrome-blue + gilt Crossing medallion boss across the Nave, Crossing, Transepts,
//! Choir and Apse hemicycle (`ADR-0132`, `Plan 0177 Phase 3`, `Plan 0223 Phase 1`).
//!
//! Every interior `(x, y)` column inside the vaulted cross-footprint evaluates a continuous
//! single-valued integer `vault_intrados_z(x, y)` (`488..=660`) backed by at least `15`
//! consecutive solid stone voxels (`vault_intrados_z ..= vault_extrados_z`), guaranteeing
//! zero vertical sky leaks through any vault web at both `5 cm` and clip levels `1..3`.

use crate::Rows;
use crate::piers::{APSE_MAIN_PIERS, arcade_span_at_x};
use crate::plan::{
    APSE_CX, APSE_CY, CHOIR_END_X, CROSSING_END_X, CROSSING_MID_X, CROSSING_START_X,
    GROUND_STORY_TOP_Z, MAIN_ARCADE_A_HI, MAIN_ARCADE_A_LO, PIER_XS, TRANSEPT_INNER_Y,
    VAULT_CROWN_Z, WEST_INNER_X, WEST_MASSIF_END_X,
};
use crate::tribunes::{
    apse_tribune_and_clerestory_at, engaged_colonnettes_at, straight_tribune_and_clerestory_at,
    transept_flank_wall_at, upper_crossing_pier_at,
};
use svet_world::MaterialId;

/// Walkable stone floor datum of the vaulted tribune galleries (`z = 236`, `11.80 m`).
pub const TRIBUNE_FLOOR_Z: i32 = GROUND_STORY_TOP_Z;
/// Top of the stone tribune roof terrace above the inner aisles and inner ambulatory (`21.40 m`).
pub const TRIBUNE_ROOF_TOP_Z: i32 = 428;
/// Top parapet cornice of the high clerestory walls and vault extrados cap (`33.80 m`).
pub const HIGH_EXTRADO_TOP_Z: i32 = 676;

/// Sexpartite double-bay definitions `(x_start, x_mid, x_end)` across West Massif, Nave and Choir.
pub const SEXPARTITE_UNITS: [(i32, i32, i32); 7] = [
    (40, 156, 296),     // West Organ double-bay (Bays 0..=1)
    (296, 436, 576),    // Nave sexpartite unit 1 (Bays 2..=3)
    (576, 716, 856),    // Nave sexpartite unit 2 (Bays 4..=5)
    (856, 996, 1136),   // Nave sexpartite unit 3 (Bays 6..=7)
    (1136, 1206, 1276), // East Nave quadripartite bay (Bay 8)
    (1556, 1670, 1784), // Choir sexpartite unit 1 (Bays 10..=11)
    (1784, 1898, 2012), // Choir sexpartite unit 2 (Bays 12..=13)
];

/// Sculpted vault boss classification on the downward-facing `33 m` rib-vault crown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BossSurface {
    None,
    /// Carved gilded foliate keystone boss (`nd-gilt`).
    Gilt,
    /// Royal ultramarine medallion field (`nd-polychrome-blue`) inside the Crossing medallion boss.
    PolychromeBlue,
}

#[inline]
fn pointed_arch_profile(v: i32, half_span: i32, spring_z: i32, crown_z: i32) -> i32 {
    let vc = v.clamp(0, half_span);
    let rise = crown_z - spring_z;
    crown_z - ((vc * (half_span + vc)) * rise) / (half_span * 2 * half_span).max(1)
}

/// Computes `(vault_web_intrados_z, on_stone_rib, boss_surface)` for the high `33 m` (`z = 660`)
/// vaults over the straight Nave, West Organ bay, Crossing/Transepts and Choir (`x in [40, 2,126)`).
fn straight_high_vault_surface(x: i32, y: i32, tdy: i32) -> Option<(i32, bool, BossSurface)> {
    let a = tdy.abs();
    let v = a / 2;
    let in_crossing_x = (CROSSING_START_X..CROSSING_END_X).contains(&x);

    // 1. Crossing & North/South Transept arms (`x in [1,276, 1,556)`, `|y| < 504`).
    if in_crossing_x && y.abs() < TRANSEPT_INNER_Y {
        let ux = (x - CROSSING_MID_X).abs();
        let ay = y.abs();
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
            let nave_z = pointed_arch_profile(v, 120, 488, VAULT_CROWN_Z);
            let web_z = nave_z.max(tr_z);
            let diag = (ux * 120 - v * 140).abs() <= 4 * 140;
            let border = ux >= 134 || (v >= 116 && ay >= 116);
            // Sculpted circular Crossing medallion boss (`r <= 16`): central gold emblem (`r <= 4`),
            // royal polychrome-blue medallion field (`4 < r <= 11`), and gilded foliate rim (`11 < r <= 16`).
            let r2 = ux * ux + v * v;
            let boss = if r2 <= 4 * 4 || (11 * 11 + 1..=16 * 16).contains(&r2) {
                BossSurface::Gilt
            } else if r2 <= 11 * 11 {
                BossSurface::PolychromeBlue
            } else {
                BossSurface::None
            };
            let on_rib = diag || border || boss != BossSurface::None;
            return Some((web_z, on_rib, boss));
        }
        // North and South Transept arm vaults (`120 <= |y| < 504`) with gilded transverse bosses:
        let on_trans = (ay - 248).abs() <= 4 || (ay - 376).abs() <= 4 || ay >= TRANSEPT_INNER_Y - 6;
        let diag_1 = (((ay - 184).abs()) * 140 - ux * 64).abs() <= 4 * 140;
        let diag_2 = (((ay - 312).abs()) * 140 - ux * 64).abs() <= 4 * 140;
        let diag_3 = (((ay - 440).abs()) * 140 - ux * 64).abs() <= 4 * 140;
        let tr_boss = ux * ux + (ay - 184).pow(2) <= 7 * 7
            || ux * ux + (ay - 312).pow(2) <= 7 * 7
            || ux * ux + (ay - 440).pow(2) <= 7 * 7;
        return Some((
            tr_z,
            on_trans || diag_1 || diag_2 || diag_3 || tr_boss,
            if tr_boss {
                BossSurface::Gilt
            } else {
                BossSurface::None
            },
        ));
    }

    // 2. Straight West Organ bay, 7-bay Nave, and 5-bay Choir.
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
    let wall_spring = if x < 98 {
        624
    } else {
        616 - ((u_bay * u_bay * 128) / (half_bay * half_bay))
    };
    let web_z = pointed_arch_profile(v, 120, wall_spring, VAULT_CROWN_Z);

    let mut on_rib = u_bay >= half_bay - 4 || (x - WEST_INNER_X) <= 5;
    let mut boss = BossSurface::None;
    for (x0, xm, x1) in SEXPARTITE_UNITS {
        if x >= x0 && x <= x1 {
            let half_d = ((x1 - x0) / 2).max(1);
            let dx = (x - xm).abs();
            on_rib |= dx <= 3;
            on_rib |= (dx * 120 - v * half_d).abs() <= 4 * half_d;
            let r2 = dx * dx + v * v;
            // Bay 8 (`xm = 1206`, east nave bay before Crossing) carries a polychrome-blue & gilt
            // foliate medallion boss (Photos `03`, `06`, `08`); all other sexpartite bosses carry `nd-gilt`.
            if xm == 1206 && r2 <= 13 * 13 {
                on_rib = true;
                boss = if (4 * 4 + 1..=9 * 9).contains(&r2) {
                    BossSurface::PolychromeBlue
                } else {
                    BossSurface::Gilt
                };
            } else if r2 <= 9 * 9 {
                on_rib = true;
                boss = BossSurface::Gilt;
            }
            break;
        }
    }
    if (2012..2126).contains(&x) {
        let xm = (2012 + 2126) / 2;
        let dx = (x - xm).abs();
        let in_boss = dx * dx + v * v <= 8 * 8;
        on_rib |= (dx * 120 - v * 57).abs() <= 4 * 57 || in_boss;
        if in_boss {
            boss = BossSurface::Gilt;
        }
    }

    Some((web_z, on_rib, boss))
}

/// Evaluates the semicircular eastern Apse hemicycle vault (`x >= APSE_CX`, `two_r < 252`),
/// radiating `7` Gothic ribs from the gilded keystone `(APSE_CX, APSE_CY, 660)` to the piers.
fn apse_high_vault_surface(x: i32, y: i32, two_r: i32) -> Option<(i32, bool, BossSurface)> {
    if x < APSE_CX || two_r >= MAIN_ARCADE_A_LO + 12 {
        return None;
    }
    let vr = two_r / 2;
    let two_x = 2 * x;
    let two_y = 2 * y;
    let mut min_pier_d2 = i32::MAX;
    for p in APSE_MAIN_PIERS {
        let dx = two_x - p[0];
        let dy = two_y - p[1];
        min_pier_d2 = min_pier_d2.min(dx * dx + dy * dy);
    }
    let dist_to_pier = ((min_pier_d2.max(0) as u32).isqrt() as i32) / 2;
    let u = (34 - dist_to_pier).clamp(0, 34);
    let wall_spring = 612 - ((u * u * 124) / (34 * 34));
    let web_z = pointed_arch_profile(vr, 120, wall_spring, VAULT_CROWN_Z);

    let rx = two_x - 2 * APSE_CX;
    let ry = two_y - (2 * APSE_CY - 1);
    let in_boss = rx * rx + ry * ry <= 18 * 18;
    let mut on_rib = rx <= 8 || in_boss;
    for p in APSE_MAIN_PIERS {
        let px = p[0] - 2 * APSE_CX;
        let py = p[1] - (2 * APSE_CY - 1);
        let cross = (rx * py - ry * px).abs();
        if rx * px + ry * py >= 0 && cross <= 7 * 268 {
            on_rib = true;
            break;
        }
    }

    Some((
        web_z,
        on_rib,
        if in_boss {
            BossSurface::Gilt
        } else {
            BossSurface::None
        },
    ))
}

/// Shielded `2050 K` (`nd-uplight-amber`) interior architectural luminaire pucks (`2 x 2`
/// voxels spaced `28–36` voxels behind stone lips, `pad == 0` only, `Plan 0224 Phase 3`):
/// pier colonnette collars (`z = 238, 376, 487`), tribune sills behind the `garde-corps`
/// (`z = 241`), and high clerestory sills (`z = 433 / 459`) washing the `33 m` vaults.
#[inline]
fn interior_uplight_at(
    x: i32,
    y: i32,
    a: i32,
    two_r: i32,
    z: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if z == 487 && (242..246).contains(&a) {
        for &px in &PIER_XS {
            if (3..=4).contains(&(x - px).abs()) {
                return Some(rows.uplight_amber);
            }
        }
    }
    if (WEST_MASSIF_END_X..CHOIR_END_X).contains(&x)
        && !(CROSSING_START_X..CROSSING_END_X).contains(&x)
        && let Some((s0, s1)) = arcade_span_at_x(x)
    {
        let bay_len = s1 - s0;
        let u_signed = x - (s0 + s1) / 2;
        let is_crossing_adj = s1 == CROSSING_START_X || s0 == CROSSING_END_X;
        let sill_z = if is_crossing_adj { 454 } else { 428 };
        if z == 241 && (272..276).contains(&a) {
            let on_puck = if bay_len >= 130 {
                (-35..=-34).contains(&u_signed)
                    || (-1..=0).contains(&u_signed)
                    || (34..=35).contains(&u_signed)
            } else {
                (-20..=-19).contains(&u_signed) || (19..=20).contains(&u_signed)
            };
            if on_puck {
                return Some(rows.uplight_amber);
            }
        }
        if z == sill_z + 5 && (244..246).contains(&a) {
            let on_puck = if bay_len >= 130 {
                (-26..=-25).contains(&u_signed)
                    || (-1..=0).contains(&u_signed)
                    || (25..=26).contains(&u_signed)
            } else {
                (-16..=-15).contains(&u_signed) || (15..=16).contains(&u_signed)
            };
            if on_puck {
                return Some(rows.uplight_amber);
            }
        }
    }
    if x >= APSE_CX
        && ((z == 241 && (272..276).contains(&two_r)) || (z == 445 && (248..252).contains(&two_r)))
        && (x + y).rem_euclid(28) < 2
    {
        let two_x = 2 * x;
        let two_y = 2 * y;
        let near_pier = APSE_MAIN_PIERS.iter().any(|p| {
            let dx = two_x - p[0];
            let dy = two_y - p[1];
            dx * dx + dy * dy <= 30 * 30
        });
        if !near_pier {
            return Some(rows.uplight_amber);
        }
    }
    None
}

/// Evaluates 3-shaft engaged pier colonnettes, vaulted tribune galleries (`z in [236, 428)`),
/// high clerestory walls + bar tracery (`z in [428, 676)`), and the unbroken `33.0 m` (`z = 660`)
/// sexpartite rib vaults with gilded keystone bosses.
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

    if pad == 0
        && let Some(m) = interior_uplight_at(x, y, a, two_r, z, rows)
    {
        return Some(m);
    }

    // 1. Continuous 3-shaft engaged colonnette bundles (`z = 236..=486`) + Crossing pier backs:
    if z <= 486 + pad
        && let Some(m) = engaged_colonnettes_at(x, a, z, pad, rows)
    {
        return Some(m);
    }
    if let Some(m) = upper_crossing_pier_at(x, a, z, pad, rows) {
        return Some(m);
    }

    // 2. Unbroken `33 m` (`z = 660`) high sexpartite rib vaults + gilded/polychrome bosses:
    let high_surface = if x < CHOIR_END_X {
        straight_high_vault_surface(x, y, tdy)
    } else {
        apse_high_vault_surface(x, y, two_r)
    };
    if let Some((web_z, on_rib, boss)) = high_surface {
        let drop = if boss != BossSurface::None { 7 } else { 6 };
        let rib_soffit = if on_rib { web_z - drop } else { web_z } - pad;
        let extrados = (web_z + 15 + pad).min(HIGH_EXTRADO_TOP_Z - 1 + pad);
        if z >= rib_soffit && z <= extrados {
            if z >= extrados - 3 {
                return Some(rows.plinth);
            }
            if z < web_z + 2 {
                match boss {
                    BossSurface::Gilt => return Some(rows.gilt),
                    BossSurface::PolychromeBlue => return Some(rows.polychrome_blue),
                    BossSurface::None if on_rib => return Some(rows.trim),
                    BossSurface::None if pad == 0 && web_z < VAULT_CROWN_Z => {
                        return Some(rows.ashlar_pale);
                    }
                    BossSurface::None => {}
                }
            }
            return Some(rows.ashlar);
        }
    }

    // 3. Straight Nave & Choir Tribune Galleries (`236..428`) and High Clerestory Walls (`240 <= a < 288`):
    if (WEST_MASSIF_END_X..CHOIR_END_X).contains(&x)
        && !(CROSSING_START_X..CROSSING_END_X).contains(&x)
        && let Some(m) = straight_tribune_and_clerestory_at(x, tdy, a, z, pad, p2, rows)
    {
        return Some(m);
    }

    // 4. West Organ Bay high clerestory walls (`x in [156, 296)`, between West Towers and Nave):
    if (156..WEST_MASSIF_END_X).contains(&x)
        && a >= MAIN_ARCADE_A_LO + 6 - p2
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

    // 5. Transept East and West high clerestory walls (`x in [1,252..1,276]` and `[1,556..1,580]`):
    if y.abs() >= MAIN_ARCADE_A_HI / 2
        && y.abs() < TRANSEPT_INNER_Y + pad
        && ((CROSSING_START_X - 24 - pad..CROSSING_START_X + pad).contains(&x)
            || (CROSSING_END_X - pad..CROSSING_END_X + 24 + pad).contains(&x))
    {
        return transept_flank_wall_at(x, y, z, pad, rows);
    }

    // 6. Semicircular Apse Tribune Gallery & High Hemicycle Clerestory (`x >= APSE_CX`):
    if x >= APSE_CX {
        return apse_tribune_and_clerestory_at(x, y, two_r, z, pad, p2, rows);
    }

    None
}
