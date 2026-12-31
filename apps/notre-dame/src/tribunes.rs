//! Three-shaft engaged Gothic pier colonnettes (`z = 176..=486`), open vaulted tribune
//! galleries with overarching pointed hood-arches, circular sub-columns with foliate capitals,
//! pierced wrought-iron + gilt `garde-corps` railings (`z in [242, 260)`), outer stained-glass
//! tribune windows, and 12th-century circular rose oculi in crossing-adjacent bays (`Plan 0223 Phase 1`).

use crate::Rows;
use crate::glass::{LANCET_GRID_H, LANCET_GRID_W, RoseKind, lancet_glass_at, rose_glass_at};
use crate::piers::{APSE_INTER_PIERS, APSE_MAIN_PIERS, arcade_span_at_x, pointed_arcade_z};
use crate::plan::{
    ARCADE_SPRING_Z, CROSSING_END_X, CROSSING_MID_X, CROSSING_START_X, INNER_AISLE_A_HI,
    INTER_ARCADE_A_HI, MAIN_ARCADE_A_HI, MAIN_ARCADE_A_LO, PIER_XS, TRANSEPT_INNER_Y,
};
use crate::tracery::clerestory_window_at;
use crate::vaults::{HIGH_EXTRADO_TOP_Z, TRIBUNE_FLOOR_Z, TRIBUNE_ROOF_TOP_Z};
use svet_world::{AIR, MaterialId};

/// Inner recessed nave/choir wall plane in half-voxel units (`a = 246`, `3` voxels = `15 cm`
/// behind `MAIN_ARCADE_A_LO = 240`), giving the 3 engaged colonnette shafts crisp 3D relief
/// in `a in [240, 246)` while preserving the `240`-voxel (`12.00 m`) clear nave span.
pub const ELEVATION_WALL_A_LO: i32 = MAIN_ARCADE_A_LO + 6;

/// Six Q14 (`16,384`) line normals at `30`-degree steps (`12` radiating wheel-rose spokes)
/// for Viollet-le-Duc's 12th-century circular rose oculi in Bays 8 and 10.
const ROSE_OCULUS_SPOKES_Q14: [[i32; 2]; 6] = [
    [0, 16384],
    [8192, 14189],
    [14189, 8192],
    [16384, 0],
    [14189, -8192],
    [8192, -14189],
];

/// Evaluates the 3 continuous engaged colonnette shafts (`dx in {-7, 0, +7}`) rising from
/// every pier capital (`z = 176`) across the gallery/clerestory elevation to the sexpartite
/// vault springer capitals (`z = 486..488`) inside the `3`-voxel relief zone `a in [240, 246)`.
///
/// Never emits any voxel at `a < MAIN_ARCADE_A_LO` (`240`), preserving the exact `240`-voxel
/// (`12.00 m`) clear span across every Nave and Choir pier station.
#[inline]
pub fn engaged_colonnettes_at(x: i32, a: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    let p2 = 2 * pad;
    if !(ARCADE_SPRING_Z..=488 + pad).contains(&z)
        || a < MAIN_ARCADE_A_LO - p2
        || a >= ELEVATION_WALL_A_LO + p2
    {
        return None;
    }
    for &px in &PIER_XS {
        let dx = x - px;
        if dx.abs() <= 10 + pad {
            let on_bague = (236..=238).contains(&z) || (374..=376).contains(&z);
            let on_capital = z >= 478;
            for c in [-7, 0, 7] {
                let sdx = (dx - c).abs();
                if sdx <= 1 + pad {
                    return Some(rows.trim);
                }
                // Moulded shaft-ring collars (`bagues`) and vault springer capitals flare by
                // `+1` voxel deeper inside `a >= 244`, keeping the front channels `a in 240..244`
                // open `AIR` all the way from `z = 176` to `z = 486`.
                if (on_bague || on_capital) && sdx <= 2 + pad && a >= MAIN_ARCADE_A_LO + 4 - p2 {
                    return Some(rows.trim);
                }
            }
            if pad == 0
                && (z == 238 || z == 376)
                && a >= MAIN_ARCADE_A_LO + 4
                && (3..=4).contains(&dx.abs())
            {
                return Some(rows.uplight_amber);
            }
            return Some(AIR);
        }
    }
    None
}

/// Evaluates the upper clustered masonry backing (`z in [236, 488]`, `a in [246, 304)`) of the
/// four monumental Crossing compound piers (`x = 1,276` and `x = 1,556`).
#[inline]
pub fn upper_crossing_pier_at(x: i32, a: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    let p2 = 2 * pad;
    if !(TRIBUNE_FLOOR_Z..=488 + pad).contains(&z)
        || a < ELEVATION_WALL_A_LO - p2
        || a >= MAIN_ARCADE_A_HI + 8 + p2
    {
        return None;
    }
    for cx in [CROSSING_START_X, CROSSING_END_X] {
        let dx = (x - cx).abs();
        if dx <= 15 + pad {
            if z >= 476 || (236..240).contains(&z) || (372..378).contains(&z) || dx >= 12 {
                return Some(rows.trim);
            }
            return Some(rows.ashlar);
        }
    }
    None
}

/// Evaluates a slender circular tribune sub-column (`z in [242, 326)`) centered at `(col_u, a = 262)`:
/// square plinth (`242..248`), true cylindrical shaft (`248..310`, radius `3` voxels = `30 cm`),
/// flaring carved foliate bell capital (`310..322`) and square abacus (`322..326`).
#[inline]
fn tribune_subcolumn_at(
    u_signed: i32,
    col_u: i32,
    a: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if !(242..326 + pad).contains(&z) {
        return None;
    }
    let du = (u_signed - col_u).abs();
    let da = (a - 262).abs() / 2;
    if du > 5 + pad || da > 5 + pad {
        return None;
    }
    // Molded square base plinth (`z in 242..248`):
    if z < 248 {
        if du <= 4 + pad && da <= 4 + pad {
            return Some(if z < 245 { rows.plinth } else { rows.trim });
        }
        return None;
    }
    // Smooth cylindrical Lutetian limestone shaft (`z in 248..310`, `du^2 + da^2 <= 3^2`):
    if z < 310 {
        let r = 3 + pad;
        if du * du + da * da <= r * r {
            return Some(rows.ashlar_pale);
        }
        return None;
    }
    // Carved flaring Gothic foliate bell capital (`z in 310..322`):
    if z < 322 {
        let r = 3 + ((z - 310) * 2) / 11 + pad;
        if du * du + da * da <= r * r {
            return Some(rows.trim);
        }
        return None;
    }
    // Square capital abacus (`z in 322..326`):
    (du <= 5 + pad && da <= 5 + pad).then_some(rows.trim)
}

/// Evaluates the pierced wrought-iron (`nd-iron`) and gilded brass (`nd-gilt`) `garde-corps`
/// balustrade railing (`z in [242, 260)`, `90 cm` tall) across each open tribune bay.
#[inline]
fn tribune_garde_corps_at(
    u_signed: i32,
    a: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if !(242..260).contains(&z) || !(258..264).contains(&a) {
        return None;
    }
    if pad > 0 {
        return Some(AIR);
    }
    // Gilded crest rail (`z == 259`) atop wrought-iron handrail (`z == 258`) and bottom bar (`242..=243`):
    if z == 259 {
        return Some(if u_signed.rem_euclid(4) == 0 {
            rows.gilt
        } else {
            rows.iron
        });
    }
    if z == 258 || z <= 243 {
        return Some(rows.iron);
    }
    // Vertical iron balusters every `8` voxels + pierced Gothic scroll & gilded floral medallion:
    let ru = u_signed.rem_euclid(8);
    if ru == 0 {
        return Some(rows.iron);
    }
    if (3..=5).contains(&ru) && (249..=252).contains(&z) {
        return Some(if ru == 4 && (z == 250 || z == 251) {
            rows.gilt
        } else {
            rows.iron
        });
    }
    if (ru == 2 || ru == 6) && (z == 246 || z == 255) {
        return Some(rows.iron);
    }
    Some(AIR)
}

/// Evaluates Viollet-le-Duc's restored 12th-century circular wheel-rose oculus (`z_center = 428`,
/// outer radius `23` = `2.30 m` diameter, `12` radiating stone spokes + `TRANSLUCENT` stained glass)
/// in the crossing-adjacent bays (`Bay 8` west of Crossing and `Bay 10` east of Crossing).
#[inline]
fn twelfth_century_rose_oculus_at(
    u_signed: i32,
    z: i32,
    a: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let dz = z - 428;
    let r2 = u_signed * u_signed + dz * dz;
    let r_out = 23 + pad;
    if r2 > r_out * r_out {
        return None;
    }
    let r_in = (18 - pad).max(6);
    if r2 >= r_in * r_in {
        return Some(if pad == 0 && a < 250 && r2 >= 21 * 21 && dz > 0 {
            rows.soffit_patina
        } else {
            rows.trim
        });
    }
    // Splayed inner (`a < 260`) and outer (`a >= 268`) embrasures stay clear `AIR`.
    let on_tracery = (260 - 2 * pad..268 + 2 * pad).contains(&a);
    if !on_tracery {
        return Some(AIR);
    }
    let on_glass = (262..=265).contains(&a) || (pad > 0 && (a - 263).abs() <= 2 * pad);
    // Central circular stone hub ring (`r in 4..=6`):
    if (4 * 4..=(6 + pad) * (6 + pad)).contains(&r2) {
        return Some(rows.trim);
    }
    if r2 >= 4 * 4 {
        let two_u = 2 * u_signed;
        let two_v = 2 * dz;
        let bar_w = 1 + pad;
        for [nx, ny] in ROSE_OCULUS_SPOKES_Q14 {
            let perp = ((two_u * nx + two_v * ny).abs()) >> 15;
            if perp <= bar_w {
                return Some(rows.trim);
            }
        }
    }
    Some(if on_glass {
        rose_glass_at(RoseKind::West, u_signed * 4, dz * 4, rows)
    } else {
        AIR
    })
}

/// Evaluates shorter 12th-century clerestory double-lancet tracery (`z in [462, 598)`) above the
/// circular 12th-century rose oculus in the crossing-adjacent bays (`Bay 8` and `Bay 10`).
#[inline]
fn crossing_adj_clerestory_at(
    u_signed: i32,
    z: i32,
    win_half: i32,
    depth: i32,
    wall_t: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if !(460 - pad..602 + pad).contains(&z) {
        return None;
    }
    let u = u_signed.abs();
    if u > win_half + 5 + pad {
        return None;
    }
    let outer_arch_z = pointed_arcade_z(u, win_half, 544, 596);
    if z >= outer_arch_z + 6 + pad {
        return None;
    }
    if u >= win_half - pad || z < 466 + pad || z >= outer_arch_z - pad {
        return Some(rows.trim);
    }
    let mid = wall_t / 2;
    if (depth - mid).abs() > 4 + pad {
        return Some(AIR);
    }
    if u <= 2 + pad {
        return Some(rows.trim);
    }
    let on_glass = depth == mid || depth == mid + 1 || (pad > 0 && (depth - mid).abs() <= pad);
    Some(if on_glass {
        let u_px = ((u_signed + win_half) * i32::from(LANCET_GRID_W)) / (2 * win_half).max(1);
        let v_px = ((z - 466) * i32::from(LANCET_GRID_H)) / 130;
        lancet_glass_at(u_px, v_px, false, rows)
    } else {
        AIR
    })
}

/// Evaluates glazed Gothic twin-lancet windows (`TRANSLUCENT` stained glass + stone mullion
/// and pointed archivolt, `z in [264, 368)`) along the outer tribune gallery exterior wall.
#[inline]
fn outer_tribune_window_at(
    u_signed: i32,
    win_half: i32,
    tdy: i32,
    a: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if !(264 - pad..372 + pad).contains(&z) {
        return None;
    }
    let u = u_signed.abs();
    if u > win_half + 5 + pad {
        return None;
    }
    let arch_z = pointed_arcade_z(u, win_half, 336, 366);
    if z >= arch_z + 6 + pad {
        return None;
    }
    if u >= win_half - pad || z < 270 + pad || z >= arch_z - pad {
        return Some(rows.trim);
    }
    // Splayed inner (`a < 498`) and outer (`a > 510`) embrasures stay open `AIR`.
    let p2 = 2 * pad;
    if !(496 - p2..=512 + p2).contains(&a) {
        return Some(AIR);
    }
    if u <= 2 + pad {
        return Some(rows.trim);
    }
    let on_glass = (502..=505).contains(&a) || (pad > 0 && (a - 504).abs() <= p2);
    Some(if on_glass {
        let u_px = ((u_signed + win_half) * i32::from(LANCET_GRID_W)) / (2 * win_half).max(1);
        let v_px = ((z - 270) * i32::from(LANCET_GRID_H)) / 96;
        lancet_glass_at(u_px, v_px, tdy > 0, rows)
    } else {
        AIR
    })
}

#[derive(Clone, Copy)]
struct TribuneBay {
    u_signed: i32,
    bay_len: i32,
    bay_half: i32,
    hood_z: i32,
    is_crossing_adj: bool,
}

/// Evaluates one open tribune gallery bay opening (`z < hood_z + 7 + pad`): circular
/// sub-columns, pierced `nd-iron` + `nd-gilt` `garde-corps` railing, pointed sub-arches,
/// recessed tympanum oculus, and overarching pointed hood-arch molding.
#[inline]
fn tribune_arcade_bay_at(bay: TribuneBay, a: i32, z: i32, pad: i32, rows: &Rows) -> MaterialId {
    let TribuneBay {
        u_signed,
        bay_len,
        bay_half,
        hood_z,
        is_crossing_adj,
    } = bay;
    let u = u_signed.abs();
    if u < bay_half - pad && z < hood_z - pad {
        if z < 242 + pad {
            return rows.trim;
        }
        // Free-standing circular sub-columns + engaged jamb colonnettes:
        if bay_len >= 130 {
            for col_u in [-50, -18, 18, 50] {
                if let Some(m) = tribune_subcolumn_at(u_signed, col_u, a, z, pad, rows) {
                    return m;
                }
            }
        } else {
            for col_u in [-37, 0, 37] {
                if let Some(m) = tribune_subcolumn_at(u_signed, col_u, a, z, pad, rows) {
                    return m;
                }
            }
        }
        // Pierced wrought-iron & gilt `garde-corps` railing (`z in [242, 260)`):
        if let Some(m) = tribune_garde_corps_at(u_signed, a, z, pad, rows) {
            return m;
        }
        if z < 260 {
            return AIR;
        }
        // Triplet (Nave) or doublet (Choir) pointed sub-arches springing from capitals (`z = 326`):
        let sub_arch_z = if bay_len >= 130 {
            let su = if u_signed < -18 {
                (u_signed + 34).abs()
            } else if u_signed > 18 {
                (u_signed - 34).abs()
            } else {
                u
            };
            pointed_arcade_z(su, 16, 326, 356) - pad
        } else {
            pointed_arcade_z((u - 19).abs(), 18, 326, 354) - pad
        };
        if z < sub_arch_z {
            return AIR;
        }
        if z < sub_arch_z + 6 {
            return rows.trim;
        }
        // Recessed tympanum + circular tympanum oculus beneath the overarching hood-arch:
        if a < 254 {
            return AIR;
        }
        let tymp_z = if is_crossing_adj { 370 } else { 382 };
        let tymp_r = if is_crossing_adj { 9 } else { 13 };
        let r2_t = u * u + (z - tymp_z) * (z - tymp_z);
        if r2_t < (tymp_r - 3 - pad).max(3).pow(2) && a < 270 {
            return AIR;
        }
        if r2_t <= (tymp_r + pad).pow(2) {
            return rows.trim;
        }
        return rows.ashlar;
    }
    // Moulded overarching pointed hood-arch archivolt & jambs:
    if pad == 0 && a < 250 && z >= hood_z + 5 {
        rows.soffit_patina
    } else {
        rows.trim
    }
}

/// Evaluates straight Nave & Choir Tribune Galleries (`z in [236, 428)`), overarching hood-arches,
/// circular sub-columns, `garde-corps` railings, 12th-century crossing-adjacent rose oculi,
/// outer tribune stained glass and High Clerestory bar tracery (`z in [428, 676)`).
pub fn straight_tribune_and_clerestory_at(
    x: i32,
    tdy: i32,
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
    let bay_half = bay_len / 2 - 18;
    let near_pier = PIER_XS.iter().any(|&px| (x - px).abs() <= 14 + pad);
    let is_crossing_adj = span.1 == CROSSING_START_X || span.0 == CROSSING_END_X;
    let hood_spring = if is_crossing_adj { 324 } else { 328 };
    let hood_crown = if is_crossing_adj { 392 } else { 416 };
    let hood_z = pointed_arcade_z(u, bay_half, hood_spring, hood_crown);
    let sill_z = if is_crossing_adj { 454 } else { 428 };

    // 1. Relief zone (`240 <= a < 246`) in front of the recessed `a = 246` nave/choir wall:
    if a >= MAIN_ARCADE_A_LO - p2 && a < ELEVATION_WALL_A_LO - p2 {
        if a >= MAIN_ARCADE_A_LO + 4 - p2 {
            if (sill_z..sill_z + 6).contains(&z) || (236..240).contains(&z) {
                return Some(rows.trim);
            }
            if !near_pier
                && u <= bay_half + 5 + pad
                && (hood_z - pad..hood_z + 6 + pad).contains(&z)
            {
                return Some(rows.trim);
            }
        }
        return Some(AIR);
    }

    // 2. Inner Nave/Choir elevation wall (`246 <= a < 288`):
    if a >= ELEVATION_WALL_A_LO - p2 && a < MAIN_ARCADE_A_HI - 8 + p2 {
        if !near_pier && u <= bay_half + 5 + pad && z < hood_z + 7 + pad {
            return Some(tribune_arcade_bay_at(
                TribuneBay {
                    u_signed,
                    bay_len,
                    bay_half,
                    hood_z,
                    is_crossing_adj,
                },
                a,
                z,
                pad,
                rows,
            ));
        }

        // Surviving 12th-century circular wheel-rose oculus in crossing-adjacent Bays 8 & 10:
        if is_crossing_adj
            && !near_pier
            && let Some(m) = twelfth_century_rose_oculus_at(u_signed, z, a, pad, rows)
        {
            return Some(m);
        }

        // Horizontal clerestory sill stringcourse:
        if (sill_z..sill_z + 6).contains(&z) {
            return Some(rows.trim);
        }

        // High Clerestory double-lancet + rose oculus bar tracery:
        if !near_pier {
            let depth = (a - ELEVATION_WALL_A_LO).max(0) / 2;
            if is_crossing_adj {
                let win_half = if bay_len >= 130 { 30 } else { 24 };
                if let Some(m) =
                    crossing_adj_clerestory_at(u_signed, z, win_half, depth, 17, pad, rows)
                {
                    return Some(m);
                }
            } else {
                let win_half = if bay_len >= 130 { 38 } else { 28 };
                if let Some(m) = clerestory_window_at(u_signed, z, win_half, depth, 17, pad, rows) {
                    return Some(m);
                }
            }
        }
        return Some(if z >= HIGH_EXTRADO_TOP_Z - 6 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    // 3. Vaulted Tribune Gallery interior & stone roof (`288 <= a < 480`, `z in [236, 428)`):
    if (MAIN_ARCADE_A_HI - 8..INNER_AISLE_A_HI).contains(&a) && z < TRIBUNE_ROOF_TOP_Z + pad {
        // Splayed exterior light-well bevel outside the 12th-century rose oculus (`z >= 412`):
        if is_crossing_adj && z >= 412 && a < 328 && u < 24 {
            return Some(AIR);
        }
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

    // 4. Outer Tribune Exterior Wall (`480 <= a < 528`, `z in [236, 428)`), with `TRANSLUCENT`
    // stained-glass twin-lancet windows illuminating the tribune gallery behind the `garde-corps`:
    if a >= INNER_AISLE_A_HI - p2 && a < INTER_ARCADE_A_HI + p2 && z < TRIBUNE_ROOF_TOP_Z + pad {
        if !near_pier {
            let win_half = if bay_len >= 130 { 28 } else { 22 };
            if let Some(m) = outer_tribune_window_at(u_signed, win_half, tdy, a, z, pad, rows) {
                return Some(m);
            }
        }
        return Some(if z >= TRIBUNE_ROOF_TOP_Z - 5 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    None
}

/// Evaluates Transept East and West high clerestory walls (`x in [1,252..1,276]` & `[1,556..1,580]`).
pub fn transept_flank_wall_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if z >= HIGH_EXTRADO_TOP_Z + pad || y.abs() >= TRANSEPT_INNER_Y + pad {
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

/// Evaluates the semicircular Apse Tribune Gallery (`garde-corps` + glazed outer windows) and
/// High Hemicycle Clerestory lancets (`x >= APSE_CX`).
pub fn apse_tribune_and_clerestory_at(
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
        if z < 372 && !near_pier {
            if z < 242 + pad {
                return Some(rows.trim);
            }
            if let Some(m) = tribune_garde_corps_at(x + y, two_r, z, pad, rows) {
                return Some(m);
            }
            if z < 260 {
                return Some(AIR);
            }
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

    // Curved Apse Tribune Outer Wall (`480 <= two_r < 528`, `z < 428`) with stained glass:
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
        if dist > 16 + pad && (274 - pad..356 + pad).contains(&z) {
            if !(496 - p2..=512 + p2).contains(&two_r) {
                return Some(AIR);
            }
            let on_glass = (502..=505).contains(&two_r) || (pad > 0 && (two_r - 504).abs() <= p2);
            if on_glass {
                let u_px = ((dist - 16).clamp(0, 31) * i32::from(LANCET_GRID_W)) / 32;
                let v_px = ((z - 274).clamp(0, 81) * i32::from(LANCET_GRID_H)) / 82;
                return Some(lancet_glass_at(u_px, v_px, y >= 34, rows));
            }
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
