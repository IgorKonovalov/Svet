//! Open chair-free diagonal black-and-white marble checkerboard paving (`damier noir et blanc`),
//! vaulted Organ Tribune Loft + dark-oak portal *tambours* & Biscornet doors, stepped Crossing
//! Sanctuary platform (`estrade`), and 14th-century polychrome sculpted Choir Screen
//! (`clôture du chœur`) (`Plan 0223 Phases 1 and 2`).

use crate::Rows;
use crate::bays::inside_cathedral_footprint;
use crate::plan::{
    APSE_CY, CENTRAL_PORTAL_Y, CHOIR_END_X, CHOIR_START_X, CROSSING_END_X, CROSSING_START_X,
    NORTH_PORTAL_Y, SOUTH_PORTAL_Y, TRANSEPT_INNER_Y, WEST_INNER_X, WEST_OUTER_X, apse_two_r,
    two_dy,
};
use crate::sacristy::sacristy_floor_at;
use svet_world::{AIR, MaterialId};

/// Evaluates a `14`-voxel (`70 cm` diagonal) 45-degree black-and-white marble diamond tile
/// (`nd-marble` vs `nd-marble-black`) at longitudinal coordinate `x` and centerline offset `dy`.
#[inline]
pub const fn marble_diamond_at(x: i32, dy: i32, rows: &Rows) -> MaterialId {
    let u = (x + dy).div_euclid(14);
    let v = (x - dy).div_euclid(14);
    if (u + v) & 1 == 0 {
        rows.marble
    } else {
        rows.marble_black
    }
}

/// Evaluates the open diagonal black-and-white marble checkerboard carpet (`|dy| < 108`,
/// `148 <= |dy| < 236`, `268 <= |dy| < 352`) and its framing pale Carrara/Lutetian stone
/// pier-base border strips (`|dy| in [108, 148)` and `[236, 268)`) for straight bays.
#[inline]
pub const fn nave_marble_floor_at(x: i32, tdy: i32, rows: &Rows) -> MaterialId {
    let dy = tdy >> 1;
    let ady = dy.abs();
    // Central 12 m Nave, Organ bay, Crossing axis and Choir diamond carpet (`|dy| < 108`):
    if ady < 108 {
        return marble_diamond_at(x, dy, rows);
    }
    // Pale stone border strip framing the central Nave carpet (`|dy| in [108, 120)`) and main
    // arcade pier plinth zone (`[120, 148)`): crisp white marble inner curb + dressed stone band.
    if ady < 148 {
        return if ady < 112 { rows.marble } else { rows.trim };
    }
    // Inner aisle diamond checkerboard (`|dy| in [148, 236)`):
    if ady < 236 {
        return marble_diamond_at(x, dy, rows);
    }
    // Pale dressed-stone border along intermediate double-aisle piers (`|dy| in [236, 268)`):
    if ady < 268 {
        return if ady < 240 || ady >= 264 {
            rows.marble
        } else {
            rows.trim
        };
    }
    // Outer aisle diamond checkerboard (`|dy| in [268, 352)`):
    if ady < 352 {
        return marble_diamond_at(x, dy, rows);
    }
    // Pale stone threshold strip along side-chapel arcade walls (`|dy| in [352, 378)`):
    if ady < 378 {
        return rows.trim;
    }
    marble_diamond_at(x, dy, rows)
}

/// Evaluates the Gothic paved floor (`z in -16..0`) inside the cathedral and Sacristy.
#[inline]
pub fn cathedral_floor_at(x: i32, y: i32, z: i32, rows: &Rows) -> Option<MaterialId> {
    if let Some(m) = sacristy_floor_at(x, y, z, rows) {
        return Some(m);
    }
    if !(-16..0).contains(&z) || !inside_cathedral_footprint(x, y) || x < WEST_OUTER_X {
        return None;
    }
    // Deep floor foundation (`z < -3`) stays uniform `rows.plinth` for O(1) brick collapse.
    if z < -3 {
        return Some(rows.plinth);
    }
    // West Portal splayed stone thresholds (`x in [0, 40)`):
    if x < WEST_INNER_X {
        return Some(rows.trim);
    }

    if x < CHOIR_END_X {
        let tdy = two_dy(x, y);
        let dy = tdy >> 1;
        let ady = dy.abs();
        // North and South Transept arms (`x in [1,276, 1,556)`, `|y| >= 148`): open diagonal
        // marble checkerboard framed by pale perimeter wall plinth borders.
        if (CROSSING_START_X..CROSSING_END_X).contains(&x) && ady >= 148 {
            if ady >= TRANSEPT_INNER_Y - 14
                || !(CROSSING_START_X + 12..CROSSING_END_X - 12).contains(&x)
            {
                return Some(rows.trim);
            }
            return Some(marble_diamond_at(x, dy, rows));
        }
        return Some(nave_marble_floor_at(x, tdy, rows));
    }

    // Semicircular Apse hemicycle, Double Ambulatory and radiating Chevet chapels (`x >= 2,126`):
    let r_vox = apse_two_r(x, y) / 2;
    if (108..148).contains(&r_vox) || (236..268).contains(&r_vox) || (352..378).contains(&r_vox) {
        return Some(if (108..112).contains(&r_vox) {
            rows.marble
        } else {
            rows.trim
        });
    }
    Some(marble_diamond_at(x, y - APSE_CY, rows))
}

/// Folded dark-oak portal door leaves with Biscornet wrought-iron & gilt scroll bands recessed
/// along the inner West Portal jambs (`x in [26, 40)`, `z in [0, 86)`, `Plan 0223 Phase 2`).
#[inline]
fn biscornet_jamb_doors_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if !(26 - pad..WEST_INNER_X + pad).contains(&x) || !(0..86 + pad).contains(&z) {
        return None;
    }
    for (py, clear_half) in [
        (SOUTH_PORTAL_Y, 47),
        (CENTRAL_PORTAL_Y, 52),
        (NORTH_PORTAL_Y, 47),
    ] {
        let dy = (y - py).abs();
        if (clear_half..clear_half + 2 + pad).contains(&dy) {
            if pad > 0 {
                return Some(rows.choir_oak);
            }
            let strap = (14..17).contains(&z)
                || (38..41).contains(&z)
                || (62..65).contains(&z)
                || (78..80).contains(&z);
            if strap {
                return Some(if (x + z) % 5 == 0 {
                    rows.gilt
                } else {
                    rows.iron
                });
            }
            if (x - 26) % 6 == 3 && (8..=16).contains(&(z % 24)) {
                return Some(rows.iron);
            }
            return Some(rows.choir_oak);
        }
    }
    None
}

/// Carved dark-oak wind-porch *tambours* (`x in [40, 100)`, `z in [0, 116)`) behind all three
/// West Portals: solid east baffle screen blocking axial sky glare while opening `48 x 68+`-voxel
/// lateral pointed-arch vestibule passages on both flanks (`Plan 0223 Phase 2`).
#[inline]
fn portal_tambour_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if !(WEST_INNER_X - pad..100 + pad).contains(&x) || !(0..116 + pad).contains(&z) {
        return None;
    }
    for (py, half_w, wall_t) in [
        (SOUTH_PORTAL_Y, 49, 4),
        (CENTRAL_PORTAL_Y, 58, 5),
        (NORTH_PORTAL_Y, 49, 4),
    ] {
        let dy = (y - py).abs();
        if dy > half_w + pad {
            continue;
        }
        if z >= 108 - pad {
            if z >= 113 {
                return Some(rows.oak_beam);
            }
            if pad == 0 && (x % 12 < 2 || dy % 12 < 2) {
                return Some(rows.oak_timber);
            }
            return Some(rows.choir_oak);
        }
        if x >= 92 - pad {
            if pad > 0 {
                return Some(rows.choir_oak);
            }
            if z < 10 {
                return Some(rows.oak_beam);
            }
            let panel_u = dy % 14;
            if panel_u <= 1
                || (36..39).contains(&z)
                || (76..80).contains(&z)
                || z >= 102
                || ((90..102).contains(&z) && (panel_u - 7).abs() >= (102 - z) / 2)
            {
                return Some(rows.oak_timber);
            }
            if (52..58).contains(&z) && (6..=8).contains(&panel_u) {
                return Some(if z == 55 && panel_u == 7 {
                    rows.gilt
                } else {
                    rows.iron
                });
            }
            return Some(rows.choir_oak);
        }
        if dy >= half_w - wall_t - pad {
            if (42 + pad..90 - pad).contains(&x) {
                let u = (x - 66).abs();
                let arch_z = 82 - (u * 14) / 24 - pad;
                if z < arch_z {
                    return Some(AIR);
                }
                if z < arch_z + 4 {
                    return Some(rows.oak_timber);
                }
            }
            return Some(if z < 10 || !(42 + pad..90 - pad).contains(&x) {
                rows.oak_beam
            } else {
                rows.choir_oak
            });
        }
        return Some(AIR);
    }
    None
}

/// Evaluates the Biscornet portal jamb doors, dark-oak portal *tambours*, and vaulted limestone
/// & carved-oak Organ Tribune Loft (`tribune d'orgue`, `z in [116, 196)`) supporting the
/// Cavaillé-Coll Grand Organ below the West Rose (`Plan 0223 Phase 2`).
pub fn organ_loft_and_tambours_at(
    x: i32,
    y: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if let Some(m) = biscornet_jamb_doors_at(x, y, z, pad, rows) {
        return Some(m);
    }
    if let Some(m) = portal_tambour_at(x, y, z, pad, rows) {
        return Some(m);
    }
    if !(WEST_INNER_X - pad..124 + pad).contains(&x)
        || !(-120 - pad..120 + pad).contains(&y)
        || !(0..196 + pad).contains(&z)
    {
        return None;
    }

    let ay = y.abs();
    // Flanking limestone Tribune Loft piers against the North & South Tower inner walls:
    if z < 176 && ay >= 106 - pad && (100 - pad..122 + pad).contains(&x) {
        return Some(if z < 18 {
            rows.plinth
        } else if (124..136).contains(&z) {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    // Upper West Wall spandrel stone (`x in [40, 48)`) and carved dark-oak lower organ-case
    // wainscoting (`x in [88, 100)`, `|y| <= 60`) sealing `z in [116, 168)` above the tambour:
    if (116 - pad..168 + pad).contains(&z) {
        if x < 48 + pad {
            return Some(if z >= 162 { rows.trim } else { rows.ashlar });
        }
        if (88 - pad..100 + pad).contains(&x) && ay <= 60 + pad {
            if pad == 0 && (ay % 12 <= 1 || z % 16 <= 1) {
                return Some(rows.oak_timber);
            }
            return Some(rows.choir_oak);
        }
    }

    // Rib-vaulted limestone Organ Tribune Loft arch & oak-decked slab (`z in [134, 176)`):
    if (134 - pad..176).contains(&z) && x < 122 + pad {
        let clamped_y = ay.min(116);
        let arch_z = 162 - (clamped_y * clamped_y * 28) / (116 * 116) - pad;
        let on_front_or_rib =
            x >= 114 - pad || (x - 80).abs() <= 2 + pad || (clamped_y - (x - 40)).abs() <= 3 + pad;
        if z >= 162 - pad || (on_front_or_rib && z >= arch_z) {
            if z >= 173 {
                return Some(rows.oak_plank);
            }
            if z >= 170 || z < arch_z + 6 {
                return Some(rows.trim);
            }
            return Some(rows.ashlar);
        }
    }

    // Carved dark-oak Organ Tribune balustrade & central Positif pipe case (`z in [176, 196)`):
    if z >= 176 - pad {
        let in_positif = ay <= 26 + pad && (114 - pad..124 + pad).contains(&x);
        let in_parapet = (114 - pad..122 + pad).contains(&x);
        if in_positif || in_parapet {
            if !(179..193).contains(&z) {
                return Some(rows.oak_beam);
            }
            if pad == 0 && in_positif && x >= 120 && ay <= 22 {
                if z >= 191 {
                    return Some(rows.gilt);
                }
                if ay % 3 != 0 {
                    return Some(rows.organ_pipe);
                }
            }
            if pad == 0 && (ay % 10 <= 1 || z == 190) {
                return Some(if z == 190 && ay % 10 == 5 {
                    rows.gilt
                } else {
                    rows.oak_timber
                });
            }
            return Some(rows.choir_oak);
        }
    }
    None
}

/// Evaluates the 3-step (`3 x 6 = 18`-voxel = `0.90 m`) white-and-black marble Crossing
/// Sanctuary platform (`estrade`, `x in [1296, 1548)`, `y in [-108, 108)`, `z in [0, 18)`)
/// supporting Jean Touret's bronze Crossing Altar (`Plan 0223 Phase 2`).
#[inline]
pub fn crossing_sanctuary_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if !(0..18 + pad).contains(&z) {
        return None;
    }
    let d = (x - (1296 - pad))
        .min((1547 + pad) - x)
        .min(y - (-108 - pad))
        .min((107 + pad) - y);
    if d < 0 {
        return None;
    }
    let step_top = (if d < 12 {
        6
    } else if d < 24 {
        12
    } else {
        18
    }) + pad;
    if z >= step_top {
        return None;
    }
    if pad > 0 || (z < step_top - 2 && d >= 27) {
        return Some(rows.marble);
    }
    let on_nosing = (d < 3 && z >= 4)
        || ((12..15).contains(&d) && z >= 10)
        || ((24..27).contains(&d) && z >= 16);
    if on_nosing {
        return Some(rows.marble_black);
    }
    if d == 0 || d == 12 || d == 24 {
        return Some(rows.marble);
    }
    Some(marble_diamond_at(x, y, rows))
}

/// Evaluates the 14th-century polychrome sculpted stone Choir Screen (`clôture du chœur`,
/// `z in [0, 92)`) enclosing the North and South Choir inter-pier arcades (`Plan 0223 Phase 2`).
#[inline]
pub fn choir_screen_at(x: i32, a: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if !(252 - 2 * pad..280 + 2 * pad).contains(&a) || !(0..92 + pad).contains(&z) {
        return None;
    }
    // Bay 14 (`x in [2012, 2126)`) central pierced wrought-iron & gilt sanctuary gate:
    if (x - 2069).abs() < 16 {
        if z >= 76 + pad {
            return None;
        }
        if !(262 - 2 * pad..270 + 2 * pad).contains(&a) {
            return Some(AIR);
        }
        if pad > 0 {
            return Some(rows.iron);
        }
        let on_bar = x.rem_euclid(4) == 0 || z == 28 || z == 54 || z >= 72;
        if on_bar {
            return Some(if z >= 73 && x.rem_euclid(4) == 0 {
                rows.gilt
            } else {
                rows.iron
            });
        }
        return Some(AIR);
    }

    let slot = (x - CHOIR_START_X).rem_euclid(14);
    let gable_u = (slot - 7).abs();
    if z >= 78 {
        let gable_top = 91 - gable_u + pad;
        if z > gable_top {
            return None;
        }
        if pad == 0 && z >= gable_top - 1 && gable_u <= 1 {
            return Some(rows.gilt);
        }
        return Some(rows.trim);
    }
    if z < 20 {
        return Some(if z < 8 { rows.plinth } else { rows.trim });
    }
    if (258..274).contains(&a) || pad > 0 {
        return Some(rows.trim);
    }
    if slot <= 1 {
        return Some(if (62..66).contains(&z) {
            rows.gilt
        } else {
            rows.trim
        });
    }
    if z >= 66 {
        return Some(if z == 70 && gable_u <= 2 {
            rows.gilt
        } else {
            rows.trim
        });
    }
    if (slot == 4 || slot == 5 || slot == 9 || slot == 10) && (24..58).contains(&z) {
        return Some(if z >= 55 {
            rows.gilt
        } else if (slot + z / 6) % 3 == 0 {
            rows.velvet
        } else {
            rows.marble
        });
    }
    if (256..276).contains(&a) {
        return Some(rows.polychrome_blue);
    }
    Some(AIR)
}
