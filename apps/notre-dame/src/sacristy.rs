//! Viollet-le-Duc and Lassus's 1850 Neo-Gothic Sacristy and Treasury (*Sacristie de Notre-Dame*)
//! on the south flank of the Choir (`x in [1,600, 2,060)`,
//! `y in [-860, -488)`, `z in [-16, 314]`, `Plan 0222 Phase 3`).
//!
//! Two vaulted ambulatory cloister galleries (`x in [1,684, 1,764)` and `[1,896, 1,976)`)
//! connect the south Choir chapels around an open-sky central cloister courtyard
//! (`x in [1,764, 1,896), y in [-720, -504)`) to the three-room vaulted Chapter and Treasury
//! range (`y in [-852, -720)` plus central south Chapter projection `y in [-860, -852)`),
//! roofed at a `55 deg` (`10 / 7`) Neo-Gothic pitch in slate, lead battens and pierced cresting.

use crate::Rows;
use crate::ashlar::ashlar_skin_at;
use crate::bays::{ZBandMask, band_mask};
use crate::glass::lancet_glass_at;
use svet_world::{AIR, MaterialId};

/// Western outer buttress plane of the Neo-Gothic Sacristy (`+80.00 m` east of West Front).
pub const SACRISTY_X_LO: i32 = 1600;
/// Eastern outer buttress plane (exclusive) of the Neo-Gothic Sacristy (`+103.00 m`).
pub const SACRISTY_X_HI: i32 = 2060;
/// Southernmost outer buttress / central Chapter bay plane (`-43.00 m` south of nave axis).
pub const SACRISTY_Y_LO: i32 = -860;
/// Northern junction plane against the south Choir perimeter wall (`-24.40 m`).
pub const SACRISTY_Y_HI: i32 = -488;
/// Highest finial voxel reached by the Sacristy gables and ridge cresting (`+15.70 m`).
pub const SACRISTY_TOP_Z: i32 = 314;

/// Inner clear open-sky central cloister courtyard bounds `[x_lo, x_hi)` and `[y_lo, y_hi)`.
pub const SACRISTY_COURT_X: (i32, i32) = (1764, 1896);
pub const SACRISTY_COURT_Y: (i32, i32) = (-720, -504);

const SOUTH_WALL_TOP_Z: i32 = 196;
const CLOISTER_WALL_TOP_Z: i32 = 152;
const SOUTH_MID_Y: i32 = -786;

/// Conservative O(1) vertical occupancy bitmask and floor flag for the Sacristy over
/// `[x0..=x1, y0..=y1]`. Bricks strictly inside the open-sky central courtyard above `z = 0`
/// return `ZBandMask::EMPTY` so they early-out to `Brick::Uniform(AIR)`.
#[inline]
pub fn sacristy_z_bands(x0: i32, x1: i32, y0: i32, y1: i32, pad: i32) -> (ZBandMask, bool) {
    if x1 < SACRISTY_X_LO - pad
        || x0 >= SACRISTY_X_HI + pad
        || y1 < SACRISTY_Y_LO - pad
        || y0 >= SACRISTY_Y_HI + pad
    {
        return (ZBandMask::EMPTY, false);
    }
    if x0 >= SACRISTY_COURT_X.0 + 2 + pad
        && x1 < SACRISTY_COURT_X.1 - 2 - pad
        && y0 >= SACRISTY_COURT_Y.0 + 2 + pad
        && y1 < SACRISTY_COURT_Y.1 - 2 - pad
    {
        return (ZBandMask::EMPTY, true);
    }
    (band_mask(0, SACRISTY_TOP_Z + pad), true)
}

/// Evaluates the Sacristy floor and open cloister garth (`z in [-16, 0)`).
///
/// Returns `rows.plinth` for `z < -3` so subsurface bricks below `z = -4` agree identically
/// with [`crate::island::SiteColumn`] on the `ground_z = 0` cathedral podium.
#[inline]
pub fn sacristy_floor_at(x: i32, y: i32, z: i32, rows: &Rows) -> Option<MaterialId> {
    if !(-16..0).contains(&z)
        || !(SACRISTY_X_LO..SACRISTY_X_HI).contains(&x)
        || !(SACRISTY_Y_LO..SACRISTY_Y_HI).contains(&y)
    {
        return None;
    }
    if z < -3 {
        return Some(rows.plinth);
    }
    // Central cloister courtyard garth (`x in [1764, 1896), y in [-720, -504)`):
    if (SACRISTY_COURT_X.0..SACRISTY_COURT_X.1).contains(&x)
        && (SACRISTY_COURT_Y.0..SACRISTY_COURT_Y.1).contains(&y)
    {
        let inset = (x - SACRISTY_COURT_X.0)
            .min(SACRISTY_COURT_X.1 - 1 - x)
            .min(y - SACRISTY_COURT_Y.0)
            .min(SACRISTY_COURT_Y.1 - 1 - y);
        if inset < 12 || (x - 1830).abs() < 8 || (y - (-612)).abs() < 8 {
            return Some(rows.cobble);
        }
        if inset < 20 {
            return Some(rows.boxwood);
        }
        return Some(rows.park);
    }
    let u = (x + y).div_euclid(14);
    let v = (x - y).div_euclid(14);
    Some(if (u + v) & 1 == 0 {
        rows.ashlar
    } else {
        rows.trim
    })
}

/// Evaluates a pointed Neo-Gothic traceried lancet window in local horizontal offset `u`
/// (`|u| <= half_w`) and vertical coordinate `z in [sill_z, crown_z]`.
#[inline]
fn lancet_window_at(
    (u, sill_z, spring_z, crown_z, half_w): (i32, i32, i32, i32, i32),
    skin_d: i32,
    z: i32,
    bay_seed: usize,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if z < sill_z || z > crown_z + 4 || u.abs() > half_w + 4 {
        return None;
    }
    let au = u.abs();
    let arch_top = if z <= spring_z {
        crown_z
    } else {
        let rise = (crown_z - spring_z).max(1);
        let t = (au.min(half_w) * 256) / half_w.max(1);
        spring_z + rise - ((t * (256 + t)) * rise) / (256 * 512)
    };
    if z > arch_top + 4 {
        return None;
    }
    if au >= half_w || z < sill_z + 3 || z >= arch_top {
        return Some(if pad == 0 && skin_d == 1 && z >= spring_z {
            rows.soffit_patina
        } else {
            rows.trim
        });
    }
    if pad > 0 {
        return Some(rows.slate);
    }
    // Central stone mullion and trefoil head tracery:
    if au <= 1 && z < spring_z + 4 {
        return Some(rows.trim);
    }
    let oculus_dz = z - (spring_z + (crown_z - spring_z) / 2);
    let r2 = u * u + oculus_dz * oculus_dz;
    if z >= spring_z && (20..=42).contains(&r2) {
        return Some(rows.trim);
    }
    if (6..=8).contains(&skin_d) {
        return Some(lancet_glass_at(
            u + (bay_seed as i32) * 37,
            z - sill_z,
            false,
            rows,
        ));
    }
    Some(AIR)
}

/// Evaluates stepped Neo-Gothic perimeter buttresses and crocketed pinnacles (`z in [0, 244]`).
#[inline]
fn sacristy_buttress_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if z > 244 + pad {
        return None;
    }
    // South facade buttress stations (`y in [-860, -852)`) and East/West gable buttresses:
    let mut hit_dist: Option<(i32, i32)> = None;
    if (-860 - pad..-848 + pad).contains(&y) {
        for &bx in &[1614, 1692, 1776, 1884, 1968, 2046] {
            let du = (x - bx).abs();
            if du <= 8 + pad {
                let reach = if z < 96 {
                    -860
                } else if z < 176 {
                    -858
                } else {
                    -856
                };
                if y >= reach - pad {
                    hit_dist = Some((du, (y - reach).max(0)));
                    break;
                }
            }
        }
    }
    if hit_dist.is_none() && (-848 - pad..-720 + pad).contains(&y) {
        for &by in &[-842, -786, -730] {
            let du = (y - by).abs();
            if du <= 8 + pad {
                let out_w = if z < 96 { 8 } else { 5 };
                if (1608 - out_w - pad..1610 + pad).contains(&x) {
                    hit_dist = Some((du, (x - (1608 - out_w)).max(0)));
                    break;
                }
                if (2050 - pad..2052 + out_w + pad).contains(&x) {
                    hit_dist = Some((du, (2052 + out_w - 1 - x).max(0)));
                    break;
                }
            }
        }
    }
    let (du, dd) = hit_dist?;
    if z >= SOUTH_WALL_TOP_Z {
        let h = z - SOUTH_WALL_TOP_Z;
        let max_h = (48 + pad).max(1);
        let allow = ((7 * (max_h - h)) / max_h).max(1) + pad;
        let crocket = if pad == 0 && h % 10 < 2 { 1 } else { 0 };
        return (du <= allow + crocket && dd <= allow + 2 + crocket).then_some(rows.trim);
    }
    if z < 20 || (92..97).contains(&z) || (172..177).contains(&z) {
        if pad == 0 && z == 95 && dd == 1 && du <= 1 {
            return Some(rows.facade_flood);
        }
        return Some(rows.plinth);
    }
    if z >= SOUTH_WALL_TOP_Z - 5 {
        return Some(rows.trim);
    }
    Some(if pad == 0 {
        ashlar_skin_at(x, y, z, dd.min(8 - du).max(0), z == 190, rows)
    } else {
        rows.ashlar
    })
}

/// Evaluates the `55 deg` (`10 / 7` slope) pitched slate-and-lead roofs, stone gables, and
/// pierced `rows.lead_crest` ridge cresting over the main South Treasury range and central
/// south Chapter cross-gable (`z >= 196`).
#[inline]
fn south_range_roof_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    let in_main_box =
        (1606 - pad..2054 + pad).contains(&x) && (-854 - pad..-718 + pad).contains(&y);
    let in_cross_box =
        (1786 - pad..1874 + pad).contains(&x) && (-860 - pad..=SOUTH_MID_Y + pad).contains(&y);
    if !in_main_box && !in_cross_box {
        return None;
    }

    let dy = (y - SOUTH_MID_Y).abs();
    let main_top = if in_main_box && dy <= 68 + pad {
        SOUTH_WALL_TOP_Z + ((68 + pad - dy) * 10) / 7
    } else {
        i32::MIN
    };
    let dx_cross = (x - 1830).abs();
    let cross_top = if in_cross_box && dx_cross <= 44 + pad {
        SOUTH_WALL_TOP_Z + ((44 + pad - dx_cross) * 10) / 7
    } else {
        i32::MIN
    };

    // East/West stone end gables (`x < 1618` or `x >= 2042`) + apex finial crosses (`z <= 314`):
    let on_end_gable = in_main_box && (x < 1618 + pad || x >= 2042 - pad);
    if on_end_gable && dy <= 68 + pad {
        if dy <= 3 + pad && z > main_top && z <= main_top + 18 + pad {
            if pad == 0 && z >= main_top + 11 && z <= main_top + 14 && dy <= 3 {
                return Some(rows.trim);
            }
            return (dy <= 1 + pad).then_some(rows.trim);
        }
        if z <= main_top + 2 {
            if z >= main_top - 4 - pad {
                return Some(rows.trim);
            }
            // Small blind trefoil gable oculus centered at `(y = -786, z = 236)`:
            let dz = z - 236;
            let r2 = dy * dy + dz * dz;
            if r2 <= 121 {
                return Some(if r2 >= 64 || pad > 0 {
                    rows.trim
                } else {
                    rows.soffit_patina
                });
            }
            let skin_d = if x < 1618 + pad {
                (x - 1608).max(0)
            } else {
                (2051 - x).max(0)
            };
            return Some(if pad == 0 {
                ashlar_skin_at(x, y, z, skin_d, false, rows)
            } else {
                rows.ashlar
            });
        }
    }

    // South Chapter cross-gable stone wall (`y < -850`, `dx_cross <= 44`):
    if in_cross_box && y < -850 + pad && z <= cross_top + 2 {
        if z >= cross_top - 4 - pad {
            return Some(rows.trim);
        }
        let skin_d = (y - (-860)).max(0);
        return Some(if pad == 0 {
            ashlar_skin_at(x, y, z, skin_d, false, rows)
        } else {
            rows.ashlar
        });
    }

    // Pierced `rows.lead_crest` ridge cresting along the main E-W `55 deg` ridge (`y = -786`):
    if in_main_box
        && (1618..2042).contains(&x)
        && dy <= 2 + pad
        && z > main_top
        && z <= main_top + 10 + pad
    {
        if pad > 0 || z <= main_top + 4 || x.rem_euclid(6) < 3 || z == main_top + 9 {
            return Some(rows.lead_crest);
        }
        return None;
    }

    let roof_top = main_top.max(cross_top);
    if roof_top == i32::MIN || z > roof_top {
        return None;
    }
    // 9-voxel thick `55 deg` pitched slate-and-lead roof shell:
    if z >= roof_top - 9 - pad {
        if pad == 0 && (x.rem_euclid(18) < 2 || z == roof_top && dy >= 64) {
            return Some(rows.lead_batten);
        }
        return Some(rows.slate);
    }
    // Interior Sacristy attic oak king-post & tie-beam frames every 44 voxels at `pad == 0`:
    if pad == 0
        && (1624..2036).contains(&x)
        && dy < 54
        && x.rem_euclid(44) < 4
        && (z < SOUTH_WALL_TOP_Z + 5 || dy <= 3 || (z - (roof_top - 12)).abs() <= 2)
    {
        return Some(rows.oak_beam);
    }
    None
}

/// Evaluates the main South Chapter & Treasury range (`x in [1,608, 2,052), y in [-860, -720)`),
/// enclosing three interconnected quadripartite rib-vaulted Gothic halls (`z in [0, 196)`).
#[inline]
fn south_range_walls_and_vaults_at(
    x: i32,
    y: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let in_cross = (1786 - pad..1874 + pad).contains(&x) && (-860 - pad..-720 + pad).contains(&y);
    let in_main = (1608 - pad..2052 + pad).contains(&x) && (-852 - pad..-720 + pad).contains(&y);
    if !in_main && !in_cross {
        return None;
    }

    let y_south_face = if (1786..1874).contains(&x) {
        -860
    } else {
        -852
    };
    let on_west_wall = x < 1624 + pad;
    let on_east_wall = x >= 2036 - pad;
    let on_south_wall = y < y_south_face + 16 + pad;
    let on_north_wall = y >= -736 - pad;

    if on_west_wall || on_east_wall || on_south_wall || on_north_wall {
        // Connecting arched doorways from the West (`x ~ 1724`) and East (`x ~ 1936`) cloister
        // galleries through the north wall (`y in [-736, -720)`) into the Chapter/Treasury halls:
        if on_north_wall {
            for &door_x in &[1724, 1830, 1936] {
                let du = (x - door_x).abs();
                let arch_z = 98 - (du * du) / 14;
                if du < 18 - pad && z < arch_z - pad {
                    return Some(AIR);
                }
                if du <= 22 && z < arch_z + 5 {
                    return Some(rows.trim);
                }
            }
        }

        // Traceried Neo-Gothic lancet windows along the south facade & east/west gables:
        if on_south_wall && !(on_west_wall || on_east_wall) {
            let skin_d = (y - y_south_face).max(0);
            for (idx, &wx) in [1653, 1734, 1812, 1848, 1926, 2007].iter().enumerate() {
                if let Some(m) =
                    lancet_window_at((x - wx, 42, 118, 156, 13), skin_d, z, idx + 3, pad, rows)
                {
                    return Some(m);
                }
            }
        } else if (on_west_wall || on_east_wall) && (-820..-752).contains(&y) {
            let skin_d = if on_west_wall {
                (x - 1608).max(0)
            } else {
                (2051 - x).max(0)
            };
            if let Some(m) =
                lancet_window_at((y - SOUTH_MID_Y, 44, 120, 160, 16), skin_d, z, 9, pad, rows)
            {
                return Some(m);
            }
        }

        if z < 20 {
            return Some(rows.plinth);
        }
        if (20..24).contains(&z) || (112..116).contains(&z) || z >= SOUTH_WALL_TOP_Z - 6 {
            return Some(rows.trim);
        }
        let skin_d = (x - 1608)
            .min(2051 - x)
            .min(y - y_south_face)
            .min(-721 - y)
            .max(0);
        let sheltered = (187..190).contains(&z);
        return Some(if pad == 0 {
            ashlar_skin_at(x, y, z, skin_d, sheltered, rows)
        } else {
            rows.ashlar
        });
    }

    // Interior of the 3 vaulted rooms (`x in [1624, 2036), y in [-836, -736)`):
    // 1. Two transverse diaphragm walls (`x in 1756..1766` and `1894..1904`) pierced by wide
    // pointed Gothic arches connecting Vestiary <-> Chapter Hall <-> Treasury:
    for &part_x in &[1761, 1899] {
        if (x - part_x).abs() <= 5 + pad {
            let dy = (y - SOUTH_MID_Y).abs();
            let arch_z = 136 - (dy * dy) / 14;
            if dy < 32 - pad && z < arch_z - pad {
                break;
            }
            if dy <= 36 && z < arch_z + 6 {
                return Some(rows.trim);
            }
            return Some(rows.ashlar);
        }
    }

    // 2. Quadripartite pointed limestone rib-vaulted ceiling (`z in [144, 196)`), sealing
    // `z in [186, 196)` solidly across every interior column:
    if z >= 186 - pad {
        return Some(rows.ashlar);
    }
    if z >= 140 {
        let bay_x = ((x - 1624).rem_euclid(68)) - 34; // -34..34 (`68`-voxel vault bays)
        let bay_y = y - SOUTH_MID_Y; // -50..50
        let domical_z = 185 - (bay_x * bay_x) / 56 - (bay_y * bay_y) / 96;
        if z >= domical_z {
            return Some(rows.ashlar);
        }
        // Diagonal and transverse `rows.trim` Gothic vault ribs projecting below the web:
        let on_diag = ((bay_x * 50) / 34 - bay_y).abs() <= 3
            || ((bay_x * 50) / 34 + bay_y).abs() <= 3
            || bay_x.abs() >= 31;
        if pad == 0 && on_diag && z >= domical_z - 5 {
            return Some(rows.trim);
        }
    }
    Some(AIR)
}

/// Evaluates the West (`x in [1,684, 1,764)`) and East (`x in [1,896, 1,976)`) ambulatory
/// connecting cloister galleries + north courtyard screen (`y in [-720, -488)`).
#[inline]
fn cloister_wings_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if !(-720 - pad..SACRISTY_Y_HI + pad).contains(&y) {
        return None;
    }

    // Low Neo-Gothic stone arcade screening the north edge of the courtyard (`y in [-504, -490)`):
    if (SACRISTY_COURT_X.0..SACRISTY_COURT_X.1).contains(&x)
        && (-504 - pad..-490 + pad).contains(&y)
        && z < 132 + pad
    {
        let bu = ((x - SACRISTY_COURT_X.0).rem_euclid(44)) - 22;
        let arch_z = 96 - (bu * bu) / 10;
        if bu.abs() < 15 - pad && (16..arch_z - pad).contains(&z) {
            return Some(if pad == 0 && bu.abs() <= 1 && z < 76 {
                rows.trim
            } else {
                AIR
            });
        }
        if z >= 124 {
            return Some(rows.trim);
        }
        return Some(if z < 16 { rows.plinth } else { rows.ashlar });
    }

    let wing_mid = if (1682 - pad..1766 + pad).contains(&x) {
        1724
    } else if (1894 - pad..1978 + pad).contains(&x) {
        1936
    } else {
        return None;
    };
    let dx = x - wing_mid;
    let adx = dx.abs();

    // `55 deg` (`10 / 7`) pitched N-S cloister wing roof (`z >= 152`):
    if z >= CLOISTER_WALL_TOP_Z {
        if adx > 42 + pad {
            return None;
        }
        let roof_top = CLOISTER_WALL_TOP_Z + ((42 + pad - adx) * 10) / 7;
        if adx <= 2 + pad && z > roof_top && z <= roof_top + 8 + pad {
            if pad > 0 || z <= roof_top + 3 || y.rem_euclid(6) < 3 {
                return Some(rows.lead_crest);
            }
            return None;
        }
        if z > roof_top || z < roof_top - 8 - pad {
            return None;
        }
        return Some(if pad == 0 && y.rem_euclid(16) < 2 {
            rows.lead_batten
        } else {
            rows.slate
        });
    }

    if adx > 40 + pad {
        return None;
    }

    // Cloister wing side walls (`adx >= 28`): courtyard wall faces `x = 1830`, outer wall faces exterior.
    if adx >= 28 - pad {
        let faces_court = (wing_mid < 1830 && dx > 0) || (wing_mid > 1830 && dx < 0);
        let bay_u = ((y - (-714)).rem_euclid(54)) - 27;
        let arch_z = 108 - (bay_u * bay_u) / 11;
        if y < -504 && bay_u.abs() < 18 - pad && (18..arch_z - pad).contains(&z) {
            if faces_court {
                // Open pointed courtyard cloister arcade with central `rows.trim` colonnette:
                if pad == 0 && bay_u.abs() <= 1 && z < 84 {
                    return Some(rows.trim);
                }
                return Some(AIR);
            }
            // Glazed outer cloister lancet:
            if pad == 0 && (34..=36).contains(&adx) {
                return Some(lancet_glass_at(bay_u, z - 18, false, rows));
            }
            return Some(if pad > 0 { rows.slate } else { AIR });
        }
        if z < 18 {
            return Some(rows.plinth);
        }
        if z >= CLOISTER_WALL_TOP_Z - 5 {
            return Some(rows.trim);
        }
        let skin_d = (40 - adx).max(0);
        return Some(if pad == 0 {
            ashlar_skin_at(x, y, z, skin_d, z == CLOISTER_WALL_TOP_Z - 6, rows)
        } else {
            rows.ashlar
        });
    }

    // Interior cloister walkway (`adx < 28`): vaulted ceiling `z in [120, 152)`, clear `AIR` below!
    if z >= 142 - pad {
        return Some(rows.ashlar);
    }
    if z >= 118 {
        let vault_z = 141 - (adx * adx) / 36;
        if z >= vault_z {
            return Some(rows.ashlar);
        }
        if pad == 0 && (y.rem_euclid(54) < 4 || z >= vault_z - 3 && adx.abs() <= 2) {
            return Some(rows.trim);
        }
    }
    Some(AIR)
}

/// Evaluates the 1850 Neo-Gothic Sacristy at `(x, y, z >= 0)`.
#[inline]
pub fn sacristy_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if !(SACRISTY_X_LO - pad..SACRISTY_X_HI + pad).contains(&x)
        || !(SACRISTY_Y_LO - pad..SACRISTY_Y_HI + pad).contains(&y)
        || !(0..=SACRISTY_TOP_Z + pad).contains(&z)
    {
        return None;
    }
    if let Some(m) = sacristy_buttress_at(x, y, z, pad, rows) {
        return Some(m);
    }
    if z >= SOUTH_WALL_TOP_Z {
        return south_range_roof_at(x, y, z, pad, rows);
    }
    if y < -720 + pad
        && let Some(m) = south_range_walls_and_vaults_at(x, y, z, pad, rows)
    {
        return Some(m);
    }
    cloister_wings_at(x, y, z, pad, rows)
}
