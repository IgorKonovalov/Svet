//! Complete cathedral shell evaluator, West Massif lower tower foundations, trumeau-divided
//! West Portals with the Portal of the Virgin triangular gable pediment, Transept perimeter
//! walls, paved interior stone floor and per-brick horizontal/vertical bitmask early-out
//! index (`Plan 0177 Phases 2 and 3`, `Plan 0222 Phase 1`).

pub use crate::ashlar::ashlar_skin_at;
pub use crate::sanctuary::{
    cathedral_floor_at, choir_screen_at, crossing_sanctuary_at, nave_marble_floor_at,
    organ_loft_and_tambours_at,
};

use crate::Rows;
use crate::buttresses::{BUTTRESS_MAX_D, FLYER_INNER_Y, PINNACLE_TOP_Z, flying_buttresses_at};
use crate::carpentry::{ATTIC_X_START, WALL_PLATE_Z, carpentry_at};
use crate::chapels::{chevet_chapel_at, porte_rouge_at, straight_chapel_at};
use crate::facade::{
    STAIR_X_HI, STAIR_X_LO, STAIR_Y_HI, STAIR_Y_LO, TRANSEPT_GABLE_STATUE_TOP_Z,
    north_tower_stair_at, transept_rose_facade_at, west_facade_upper_at,
};
use crate::fleche::{FLECHE_MAX_HALF_EXTENT, fleche_at};
use crate::piers::{apse_piers_and_ambulatory_at, straight_piers_and_aisles_at};
use crate::plan::{
    APSE_CX, APSE_CY, ARCADE_SPRING_Z, CATHEDRAL_MAX, CATHEDRAL_MIN, CENTRAL_PORTAL_Y,
    CHAPEL_CLEAR_A_HI, CHAPEL_WALL_A_HI, CHOIR_END_X, CHOIR_START_X, CROSSING_END_X,
    CROSSING_MID_X, CROSSING_START_X, FLECHE_TOP_Z, GROUND_STORY_TOP_Z, INNER_AISLE_A_HI,
    INTER_ARCADE_A_HI, MAIN_ARCADE_A_HI, MAIN_ARCADE_A_LO, NAVE_END_X, NAVE_START_X,
    NORTH_PORTAL_Y, NORTH_TOWER_Y_HI, NORTH_TOWER_Y_LO, OUTER_AISLE_A_HI, OUTER_WALL_A_HI, PIER_XS,
    SOUTH_PORTAL_Y, SOUTH_TOWER_Y_HI, SOUTH_TOWER_Y_LO, TOURELLE_TOP_Z, TRANSEPT_INNER_Y,
    TRANSEPT_OUTER_Y, WEST_INNER_X, WEST_MASSIF_END_X, WEST_OUTER_X, apse_two_r, two_dy,
};
use crate::roof::{
    ROOF_CREST_TOP_Z, ROOF_PARAPET_HALF_W, TRANSEPT_PARAPET_HALF_W, WEST_GABLE_STATUE_TOP_Z,
    roof_at,
};
use crate::sacristy::{sacristy_at, sacristy_z_bands};
use crate::tribunes::engaged_colonnettes_at;
use crate::vaults::{HIGH_EXTRADO_TOP_Z, TRIBUNE_ROOF_TOP_Z, upper_vessel_and_vaults_at};
use svet_world::{AIR, MaterialId};

/// Exact `8`-voxel (`1`-brick) vertical band mask (`256 * 8 = 2,048` voxels = `102.4 m`,
/// covering `z = 0..2,048` across the `69 m` West Towers and `96 m` crossing *fleche* at
/// single-brick vertical resolution).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ZBandMask(pub [u64; 4]);

impl ZBandMask {
    pub const EMPTY: Self = Self([0; 4]);

    #[inline]
    pub const fn is_empty(self) -> bool {
        (self.0[0] | self.0[1] | self.0[2] | self.0[3]) == 0
    }

    #[inline]
    pub const fn intersects(self, other: Self) -> bool {
        ((self.0[0] & other.0[0])
            | (self.0[1] & other.0[1])
            | (self.0[2] & other.0[2])
            | (self.0[3] & other.0[3]))
            != 0
    }

    #[inline]
    pub const fn or(self, other: Self) -> Self {
        Self([
            self.0[0] | other.0[0],
            self.0[1] | other.0[1],
            self.0[2] | other.0[2],
            self.0[3] | other.0[3],
        ])
    }
}

/// Converts an inclusive vertical interval `[z_lo, z_hi]` (`z >= 0`) into an exact `8`-voxel
/// (`BRICK_EDGE`) [`ZBandMask`].
#[inline]
pub const fn band_mask(z_lo: i32, z_hi: i32) -> ZBandMask {
    if z_hi < 0 || z_lo > z_hi {
        return ZBandMask::EMPTY;
    }
    let b0 = (if z_lo < 0 { 0 } else { z_lo } / 8) as u32;
    let b1 = (z_hi / 8) as u32;
    if b0 >= 256 {
        return ZBandMask::EMPTY;
    }
    let hi = if b1 >= 255 { 255 } else { b1 };
    let mut words = [0u64; 4];
    let mut w = 0u32;
    while w < 4 {
        let w_lo = w * 64;
        let w_hi = w_lo + 63;
        if hi >= w_lo && b0 <= w_hi {
            let s = b0.saturating_sub(w_lo);
            let e = if hi < w_hi { hi - w_lo } else { 63 };
            let len = e - s + 1;
            words[w as usize] = if len >= 64 {
                u64::MAX
            } else {
                ((1u64 << len) - 1) << s
            };
        }
        w += 1;
    }
    ZBandMask(words)
}

/// Tests whether `(x, y)` lies inside the paved cathedral floor and foundation footprint.
#[inline]
pub fn inside_cathedral_footprint(x: i32, y: i32) -> bool {
    if !(WEST_OUTER_X - 24..=CATHEDRAL_MAX[0]).contains(&x)
        || !(CATHEDRAL_MIN[1]..=CATHEDRAL_MAX[1]).contains(&y)
    {
        return false;
    }
    if x < WEST_MASSIF_END_X {
        return x >= -16 && (SOUTH_TOWER_Y_LO - 16..NORTH_TOWER_Y_HI + 16).contains(&y);
    }
    if (CROSSING_START_X - 24..CROSSING_END_X + 24).contains(&x)
        && (-TRANSEPT_OUTER_Y - 16..=TRANSEPT_OUTER_Y + 16).contains(&y)
    {
        return true;
    }
    if x < CHOIR_END_X {
        return two_dy(x, y).abs() < OUTER_WALL_A_HI + 32;
    }
    apse_two_r(x, y) < OUTER_WALL_A_HI + 32
}

/// Evaluates the triangular crocketed Gothic gable pediment crowning the northern
/// **Portal of the Virgin** (`NORTH_PORTAL_Y = +198`, `x in [-12, 2)`, `z in [120, 246]`),
/// shared across ground (`z < 236`) and upper (`z >= 236`) West Front evaluators (`Plan 0222`).
#[inline]
pub fn virgin_portal_gable_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if !(-12 - pad..2 + pad).contains(&x) || !(120..=246 + pad).contains(&z) {
        return None;
    }
    let dy = (y - NORTH_PORTAL_Y).abs();
    if dy > 66 + pad {
        return None;
    }
    // Keep strictly outside the Portal of the Virgin's pointed outer archivolt extrados:
    let out_d = (20 - x).clamp(0, 36);
    let splay = out_d / 3;
    let splay_half = (47 + splay).max(1);
    let spring_z = 86;
    let crown_z = 132 + splay / 2;
    let t = (dy.clamp(0, splay_half) * 256) / splay_half;
    let arch_extrados = crown_z - ((t * (256 + t)) * (crown_z - spring_z)) / (256 * 512) + 12;
    if dy <= splay_half + 8 && z < arch_extrados {
        return None;
    }

    let gable_z = 242 - (dy * 120) / 66;
    let crocket = if pad == 0 && (dy <= 2 || dy % 8 < 3) {
        3
    } else {
        0
    };
    if z > gable_z + crocket + pad {
        return None;
    }
    // Crocketed raking coping and sheltered soffit shadow under the coping:
    if z >= gable_z - 5 - pad {
        return Some(rows.trim);
    }
    if pad == 0 && z >= gable_z - 7 {
        return Some(rows.soffit_patina);
    }
    if x < -9 - pad {
        return None;
    }

    // Recessed blind trefoil roundel centered inside the Virgin gable tympanum `(198, 192)`:
    let dz = z - 192;
    let r2 = dy * dy + dz * dz;
    if r2 <= (15 + pad) * (15 + pad) {
        if r2 >= (11 - pad) * (11 - pad) {
            return Some(rows.trim);
        }
        if pad == 0 {
            if x < -6 {
                return Some(AIR);
            }
            // Three Gothic trefoil cusps inside the roundel:
            let cusp_top = dy <= 3 && dz >= 4;
            let cusp_side = dz <= -2 && (dy - 5).abs() <= 2;
            return Some(if cusp_top || cusp_side {
                rows.trim
            } else {
                rows.soffit_patina
            });
        }
        return Some(rows.trim);
    }

    Some(if pad == 0 {
        ashlar_skin_at(x, y, z, (x + 9).max(0), false, rows)
    } else {
        rows.ashlar
    })
}

/// Evaluates one of the three deeply splayed Gothic West Portals through `x in [-16, 40)`,
/// including central trumeau piers + trumeau statues (preserving `>= 44`-voxel clear door
/// leaves on either side) and stepped jamb-statue colonnettes (`Plan 0222 Phase 1`).
#[inline]
fn west_portal_carve(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    let portals = [
        (SOUTH_PORTAL_Y, 47, 126),
        (CENTRAL_PORTAL_Y, 52, 144),
        (NORTH_PORTAL_Y, 47, 132),
    ];
    let out_d = (20 - x).clamp(0, 36);
    let splay = out_d / 3;

    for (py, clear_half, crown_z) in portals {
        let dy = (y - py).abs();
        let splay_half = clear_half + splay - pad;
        if dy <= splay_half + 8 {
            let spring_z = 86;
            let apex_z = crown_z + splay / 2;
            let rise = apex_z - spring_z;
            let t = (dy.clamp(0, splay_half.max(1)) * 256) / splay_half.max(1);
            let arch_z = apex_z - ((t * (256 + t)) * rise) / (256 * 512) - pad;
            if dy < splay_half && z < arch_z {
                // Stone tympanum backing (`z >= 92`, behind stamped `.vox` portal tympana):
                if z >= 92 && (22..34).contains(&x) && dy < clear_half {
                    return Some(rows.trim);
                }
                // Central trumeau pier + statue (`x in [16, 32)`, `z < 92`), leaving `>= 44`-voxel
                // clear door leaves on both left and right (`47 - 3 = 44`, `52 - 3 = 49`):
                if (16..32).contains(&x) && z < 92 {
                    if z < 16 && dy <= 2 + pad && x >= 18 {
                        return Some(rows.plinth);
                    }
                    if (16..42).contains(&z) && dy <= 1 + pad && x >= 18 {
                        return Some(rows.trim);
                    }
                    if pad == 0 && (42..80).contains(&z) && (16..24).contains(&x) && dy <= 2 {
                        return Some(rows.trim);
                    }
                    if (42..80).contains(&z) && dy <= 1 + pad && x >= 18 {
                        return Some(rows.trim);
                    }
                    if z >= 80 && dy <= 3 + pad && x >= 17 {
                        return Some(if pad == 0 && z >= 89 {
                            rows.soffit_patina
                        } else {
                            rows.trim
                        });
                    }
                }
                // Stepped jamb-statue colonnettes along the splayed outer portal jambs:
                if pad == 0 && (-14..20).contains(&x) && z < 86 && dy >= splay_half - 2 {
                    if z < 24 {
                        return Some(rows.plinth);
                    }
                    if z < 38 {
                        return Some(rows.trim);
                    }
                    if z < 76 {
                        return Some(if out_d % 6 < 4 {
                            rows.trim
                        } else {
                            rows.soffit_patina
                        });
                    }
                    return Some(if z >= 83 {
                        rows.soffit_patina
                    } else {
                        rows.trim
                    });
                }
                return Some(AIR);
            }
            if dy <= splay_half + 8 && z < arch_z + 12 {
                if pad == 0 && out_d > 0 && out_d % 6 >= 4 && z >= 86 {
                    return Some(rows.soffit_patina);
                }
                return Some(rows.trim);
            }
        }
    }
    None
}

/// Evaluates the West Massif ground story (`x in [-16, 296)`, `z in [0, 236)`).
pub fn west_massif_ground_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if !(WEST_OUTER_X - 16 - pad..WEST_MASSIF_END_X).contains(&x)
        || !(SOUTH_TOWER_Y_LO - 16 - pad..NORTH_TOWER_Y_HI + 16 + pad).contains(&y)
        || !(0..GROUND_STORY_TOP_Z).contains(&z)
    {
        return None;
    }

    if (STAIR_X_LO..STAIR_X_HI).contains(&x) && (STAIR_Y_LO..STAIR_Y_HI).contains(&y) {
        return north_tower_stair_at(x, y, z, pad, rows);
    }

    if let Some(m) = organ_loft_and_tambours_at(x, y, z, pad, rows) {
        return Some(m);
    }

    if x < WEST_INNER_X {
        if let Some(m) = west_portal_carve(x, y, z, pad, rows) {
            return Some(m);
        }
        if let Some(m) = virgin_portal_gable_at(x, y, z, pad, rows) {
            return Some(m);
        }
    }

    if x < WEST_OUTER_X {
        let buttresses = [(-384, -336), (-144, -112), (112, 146), (364, 416)];
        for (blo, bhi) in buttresses {
            if (blo - pad..bhi + pad).contains(&y) {
                if z < 24 {
                    return Some(rows.plinth);
                }
                if (24..28).contains(&z) || z >= GROUND_STORY_TOP_Z - 5 {
                    return Some(rows.trim);
                }
                // Carved buttress statue niche (`z in [44, 114)` on front buttress face):
                let b_mid = (blo + bhi) / 2;
                let bu = (y - b_mid).abs();
                if pad == 0 && x < -10 && (44..114).contains(&z) && bu <= 7 {
                    if z >= 104 {
                        return Some(if z >= 110 {
                            rows.trim
                        } else {
                            rows.soffit_patina
                        });
                    }
                    if bu <= 2 && (48..96).contains(&z) && x >= -14 {
                        return Some(rows.trim);
                    }
                    if x < -12 && bu < 6 {
                        return Some(AIR);
                    }
                }
                if pad == 0 {
                    let skin_d = (x + 16).min(y - blo).min(bhi - 1 - y);
                    let sheltered = (228..231).contains(&z);
                    return Some(ashlar_skin_at(x, y, z, skin_d, sheltered, rows));
                }
                return Some(rows.ashlar);
            }
        }
        return None;
    }

    if !(SOUTH_TOWER_Y_LO - pad..NORTH_TOWER_Y_HI + pad).contains(&y) {
        return None;
    }
    if x < WEST_INNER_X {
        if z < 24 {
            return Some(rows.plinth);
        }
        if (24..28).contains(&z) || z >= GROUND_STORY_TOP_Z - 5 {
            return Some(rows.trim);
        }
        if pad == 0 {
            let skin_d = x.min(y - SOUTH_TOWER_Y_LO).min(NORTH_TOWER_Y_HI - 1 - y);
            return Some(ashlar_skin_at(
                x,
                y,
                z,
                skin_d,
                (228..231).contains(&z),
                rows,
            ));
        }
        return Some(rows.ashlar);
    }

    if (SOUTH_TOWER_Y_HI..NORTH_TOWER_Y_LO).contains(&y) {
        return None;
    }

    if y < SOUTH_TOWER_Y_LO + 28 + pad || y >= NORTH_TOWER_Y_HI - 24 - pad {
        if z < 24 {
            return Some(rows.plinth);
        }
        if pad == 0 {
            let skin_d = (y - SOUTH_TOWER_Y_LO).min(NORTH_TOWER_Y_HI - 1 - y);
            return Some(ashlar_skin_at(
                x,
                y,
                z,
                skin_d,
                (228..231).contains(&z),
                rows,
            ));
        }
        return Some(rows.ashlar);
    }

    if x >= WEST_MASSIF_END_X - 24 - pad {
        let a = two_dy(x, y).abs();
        let in_inner_open = (316..460).contains(&a) && z < 196 - pad;
        let in_outer_open = (548..688).contains(&a) && z < 188 - pad;
        if in_inner_open || in_outer_open {
            return Some(AIR);
        }
        return Some(if z < 24 { rows.plinth } else { rows.ashlar });
    }

    if z >= 216 - pad {
        return Some(if z >= GROUND_STORY_TOP_Z - 4 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    None
}

/// Evaluates the North and South Transept ground-story perimeter walls (`x in [1,252, 1,580)`).
pub fn transept_ground_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if !(CROSSING_START_X - 28 - pad..CROSSING_END_X + 28 + pad).contains(&x)
        || !(0..GROUND_STORY_TOP_Z).contains(&z)
    {
        return None;
    }
    let ay = y.abs();
    if ay < CHAPEL_CLEAR_A_HI / 2 - pad || ay >= TRANSEPT_OUTER_Y + 16 + pad {
        return None;
    }

    let on_corner = ((CROSSING_START_X - 24..CROSSING_START_X + 8).contains(&x)
        || (CROSSING_END_X - 8..CROSSING_END_X + 24).contains(&x))
        && ay >= CHAPEL_CLEAR_A_HI / 2;
    if on_corner {
        if z < 24 {
            return Some(rows.plinth);
        }
        if pad == 0 {
            let dx_edge = (x - (CROSSING_START_X - 24))
                .abs()
                .min((CROSSING_END_X + 23 - x).abs());
            let dy_edge = (TRANSEPT_OUTER_Y + 15 - ay).max(0);
            let skin_d = dx_edge.min(dy_edge);
            return Some(ashlar_skin_at(
                x,
                y,
                z,
                skin_d,
                (228..231).contains(&z),
                rows,
            ));
        }
        return Some(rows.ashlar);
    }

    if (CROSSING_START_X..CROSSING_END_X).contains(&x) && ay >= TRANSEPT_INNER_Y - pad {
        if ay >= TRANSEPT_OUTER_Y + pad {
            return None;
        }
        let ux = (x - 1416).abs();
        if ux < 30 - pad && z < 104 - pad {
            return Some(AIR);
        }
        if ux <= 36 && z < 112 {
            return Some(rows.trim);
        }
        if z < 24 {
            return Some(rows.plinth);
        }
        if z >= GROUND_STORY_TOP_Z - 5 {
            return Some(rows.trim);
        }
        if pad == 0 {
            let skin_d = (TRANSEPT_OUTER_Y - 1 - ay).max(0);
            return Some(ashlar_skin_at(
                x,
                y,
                z,
                skin_d,
                (228..231).contains(&z),
                rows,
            ));
        }
        return Some(rows.ashlar);
    }

    if ay < TRANSEPT_OUTER_Y + pad
        && ((CROSSING_START_X - 24 - pad..CROSSING_START_X).contains(&x)
            || (CROSSING_END_X..CROSSING_END_X + 24 + pad).contains(&x))
    {
        if z < 24 {
            return Some(rows.plinth);
        }
        if pad == 0 {
            let skin_d = if x < CROSSING_START_X {
                x - (CROSSING_START_X - 24)
            } else {
                (CROSSING_END_X + 23) - x
            };
            return Some(ashlar_skin_at(
                x,
                y,
                z,
                skin_d,
                (228..231).contains(&z),
                rows,
            ));
        }
        return Some(rows.ashlar);
    }

    None
}

/// Evaluates the complete pre-fire Gothic limestone shell at `(x, y, z)` (`pad = 0` for exact
/// `5 cm` chunks, `pad = cell_edge / 2` for coarse clip levels `1..3`), returning `None`
/// outside the cathedral so [`crate::island::SiteColumn`] supplies the surrounding basin.
pub fn cathedral_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if x < CATHEDRAL_MIN[0] - pad
        || x > CATHEDRAL_MAX[0] + pad
        || y < CATHEDRAL_MIN[1] - pad
        || y > CATHEDRAL_MAX[1] + pad
        || z > FLECHE_TOP_Z + pad
    {
        return None;
    }
    if z < 0 {
        return cathedral_floor_at(x, y, z, rows);
    }

    let tdy = two_dy(x, y);
    let a = tdy.abs();
    let tr = if x >= APSE_CX - pad {
        apse_two_r(x, y)
    } else {
        i32::MAX
    };

    // Continuous 3-shaft engaged pier colonnettes (`z in [176, 486]`, `a in [240, 246)`)
    // take precedence across boundary pier stations (`296`, `1276`, `1556`, `2126`).
    if (ARCADE_SPRING_Z..=486 + pad).contains(&z)
        && let Some(m) = engaged_colonnettes_at(x, a, z, pad, rows)
    {
        return Some(m);
    }

    if z < GROUND_STORY_TOP_Z {
        if let Some(m) = crossing_sanctuary_at(x, y, z, pad, rows) {
            return Some(m);
        }
        if let Some(m) = west_massif_ground_at(x, y, z, pad, rows) {
            return Some(m);
        }
        if let Some(m) = transept_ground_at(x, y, z, pad, rows) {
            return Some(m);
        }
        if x < CHOIR_END_X {
            if tdy > 0
                && let Some(m) = porte_rouge_at(x, y, tdy, z, pad, rows)
            {
                return Some(m);
            }
            if let Some(m) = straight_piers_and_aisles_at(x, tdy, a, z, pad, rows) {
                return Some(m);
            }
            if let Some(m) = straight_chapel_at(x, a, z, pad, rows, true) {
                return Some(m);
            }
        } else {
            if let Some(m) = apse_piers_and_ambulatory_at(x, y, tr, z, pad, rows) {
                return Some(m);
            }
            if let Some(m) = chevet_chapel_at(x, y, tr, z, pad, rows, true) {
                return Some(m);
            }
        }
        if let Some(m) = flying_buttresses_at(x, y, tdy, tr, z, pad, rows) {
            return Some(m);
        }
        return sacristy_at(x, y, z, pad, rows);
    }

    // Upper stories (`z >= 236`): West Facade & `69 m` Towers + corner tourelles, Transept Roses,
    // Vaulted Tribunes, Clerestory Bar Tracery, `33 m` Sexpartite Rib Vaults, La Foret Oak
    // Carpentry, Two-Tier `15 m` Flying Buttresses, and Neo-Gothic Sacristy `55 deg` pitched roof.
    if let Some(m) = west_facade_upper_at(x, y, z, pad, rows) {
        return Some(m);
    }
    if let Some(m) = transept_rose_facade_at(x, y, z, pad, rows) {
        return Some(m);
    }
    if let Some(m) = upper_vessel_and_vaults_at(x, y, tdy, tr, z, pad, rows) {
        return Some(m);
    }
    if let Some(m) = fleche_at(x, y, z, pad, rows) {
        return Some(m);
    }
    if let Some(m) = roof_at(x, y, tdy, tr, z, pad, rows) {
        return Some(m);
    }
    if let Some(m) = carpentry_at(x, y, tdy, tr, z, pad, rows) {
        return Some(m);
    }
    if let Some(m) = flying_buttresses_at(x, y, tdy, tr, z, pad, rows) {
        return Some(m);
    }
    sacristy_at(x, y, z, pad, rows)
}

fn straight_z_bands(x0: i32, x1: i32, y0: i32, y1: i32, pad: i32) -> ZBandMask {
    let ground_top = GROUND_STORY_TOP_Z - 1 + pad;
    let full_ground = band_mask(0, ground_top);
    let aisle_ceil = band_mask(204 - pad, ground_top);
    let tribune_ceil = band_mask(388 - pad, TRIBUNE_ROOF_TOP_Z - 1 + pad);
    let arcade_band = band_mask(ARCADE_SPRING_Z - pad, ground_top);
    let high_vault_band = band_mask(480 - pad, HIGH_EXTRADO_TOP_Z + pad);
    let clerestory_band = band_mask(GROUND_STORY_TOP_Z, HIGH_EXTRADO_TOP_Z + pad);

    let cy_a = crate::plan::centerline_y(x0);
    let cy_b = crate::plan::centerline_y(x1);
    let tdy_min = 2 * (y0 - cy_a.max(cy_b)) + 1;
    let tdy_max = 2 * (y1 - cy_a.min(cy_b)) + 1;
    let a_min = if tdy_min <= 0 && tdy_max >= 0 {
        0
    } else {
        tdy_min.abs().min(tdy_max.abs())
    };
    let a_max = tdy_min.abs().max(tdy_max.abs());
    let p2 = 2 * pad;
    let mut mask = ZBandMask::EMPTY;

    if a_min < MAIN_ARCADE_A_LO + 24 {
        mask = mask.or(high_vault_band);
    }
    if x1 >= ATTIC_X_START - 8 - pad && a_min <= ROOF_PARAPET_HALF_W * 2 + p2 + 8 {
        let roof_hi = if x0 <= ATTIC_X_START + 4 + pad {
            WEST_GABLE_STATUE_TOP_Z
        } else {
            ROOF_CREST_TOP_Z
        };
        mask = mask.or(band_mask(WALL_PLATE_Z - 4 - pad, roof_hi + pad));
    }

    let near_pier = PIER_XS
        .iter()
        .any(|&px| x1 >= px - 15 - pad && x0 <= px + 15 + pad);
    let near_crossing_pier = [CROSSING_START_X, CROSSING_END_X]
        .into_iter()
        .any(|cx| x1 >= cx - 16 - pad && x0 <= cx + 16 + pad);
    let outside_crossing = x0 < CROSSING_START_X || x1 >= CROSSING_END_X;

    let bay_u_range = crate::piers::arcade_span_at_x(x0)
        .filter(|&s| Some(s) == crate::piers::arcade_span_at_x(x1))
        .map(|(blo, bhi)| {
            let mid = (blo + bhi) / 2;
            let d0 = x0 - mid;
            let d1 = x1 - mid;
            let u_min = if d0 <= 0 && d1 >= 0 {
                0
            } else {
                d0.abs().min(d1.abs())
            };
            (u_min, d0.abs().max(d1.abs()), bhi - blo)
        });

    let mid_arcade_band = match bay_u_range {
        Some((_, u_max, blen)) if !near_pier && u_max < blen / 4 => {
            band_mask(202 - pad, ground_top)
        }
        _ => arcade_band,
    };

    if near_crossing_pier && a_max >= MAIN_ARCADE_A_LO - p2 && a_min < MAIN_ARCADE_A_HI + 8 + p2 {
        mask = mask
            .or(full_ground)
            .or(band_mask(GROUND_STORY_TOP_Z, 492 + pad));
    }
    if a_max >= MAIN_ARCADE_A_LO - p2 && a_min < MAIN_ARCADE_A_HI + p2 {
        mask = mask.or(if near_pier {
            full_ground
        } else {
            mid_arcade_band
        });
    }
    if x1 >= CHOIR_START_X - pad && x0 < CHOIR_END_X + pad && a_max >= 252 - p2 && a_min < 280 + p2
    {
        mask = mask.or(band_mask(0, 96 + pad));
    }
    if x1 >= 156
        && outside_crossing
        && a_max >= MAIN_ARCADE_A_LO - p2
        && a_min < MAIN_ARCADE_A_HI - 8 + p2
    {
        let tribune_open = matches!(
            bay_u_range,
            Some((u_min, u_max, blen))
                if !near_pier
                    && u_max < blen / 2 - 24 - pad
                    && if blen >= 130 {
                        !(u_min <= 24 + pad && u_max >= 12 - pad)
                    } else {
                        u_min > 6 + pad
                    }
        );
        if tribune_open {
            mask = mask
                .or(band_mask(GROUND_STORY_TOP_Z, 260 + pad))
                .or(band_mask(324 - pad, HIGH_EXTRADO_TOP_Z + pad));
        } else {
            mask = mask.or(clerestory_band);
        }
    }

    if x1 >= WEST_MASSIF_END_X && outside_crossing {
        if a_max >= MAIN_ARCADE_A_HI - 8 && a_min < INNER_AISLE_A_HI {
            mask = mask.or(aisle_ceil).or(tribune_ceil);
        }
        if a_max >= INNER_AISLE_A_HI - p2 && a_min < INTER_ARCADE_A_HI + p2 {
            let near_inter_pier = PIER_XS[1..]
                .iter()
                .any(|&px| x1 >= px - 13 - pad && x0 <= px + 13 + pad);
            mask = mask
                .or(if near_inter_pier {
                    full_ground
                } else {
                    mid_arcade_band
                })
                .or(band_mask(GROUND_STORY_TOP_Z, TRIBUNE_ROOF_TOP_Z - 1 + pad));
        }
        if a_max >= INTER_ARCADE_A_HI && a_min < OUTER_AISLE_A_HI {
            mask = mask.or(aisle_ceil);
        }
    }

    let in_chapel_x =
        (x1 >= NAVE_START_X && x0 < NAVE_END_X) || (x1 >= CHOIR_START_X && x0 < CHOIR_END_X);
    if in_chapel_x && a_max >= OUTER_AISLE_A_HI - p2 && a_min < OUTER_WALL_A_HI + 32 + p2 {
        let hits_outer_wall = a_max >= CHAPEL_CLEAR_A_HI - p2;
        let hits_door_wall = a_min < CHAPEL_WALL_A_HI + p2;
        let near_part = PIER_XS[1..]
            .iter()
            .any(|&px| x1 >= px - 10 - pad && x0 <= px + 10 + pad);
        if hits_outer_wall || near_part {
            mask = mask.or(full_ground);
        } else if hits_door_wall {
            let in_open_door = matches!(bay_u_range, Some((_, u_max, _)) if u_max < 23 - pad);
            mask = mask.or(if in_open_door {
                band_mask(64 - pad, ground_top)
            } else {
                full_ground
            });
        } else {
            mask = mask.or(aisle_ceil);
        }
    }

    let near_flyer = PIER_XS[1..].iter().any(|&px| {
        px != CROSSING_START_X && px != CROSSING_END_X && x1 >= px - 12 - pad && x0 <= px + 12 + pad
    });
    let max_flyer_a = 2 * (FLYER_INNER_Y + BUTTRESS_MAX_D);
    if near_flyer && a_max >= 288 - p2 && a_min <= max_flyer_a + p2 {
        mask = mask.or(if a_max >= 888 - p2 {
            band_mask(0, PINNACLE_TOP_Z + pad)
        } else {
            band_mask(342 - pad, PINNACLE_TOP_Z + pad)
        });
    }
    mask
}

fn apse_z_bands(x0: i32, x1: i32, y0: i32, y1: i32, pad: i32) -> ZBandMask {
    let ground_top = GROUND_STORY_TOP_Z - 1 + pad;
    let full_ground = band_mask(0, ground_top);
    let aisle_ceil = band_mask(204 - pad, ground_top);
    let tribune_ceil = band_mask(388 - pad, TRIBUNE_ROOF_TOP_Z - 1 + pad);
    let high_vault_band = band_mask(480 - pad, HIGH_EXTRADO_TOP_Z + pad);
    let clerestory_band = band_mask(GROUND_STORY_TOP_Z, HIGH_EXTRADO_TOP_Z + pad);

    let cx_lo = x0.max(APSE_CX);
    let tdx_min = 2 * cx_lo - 2 * APSE_CX;
    let tdx_max = (2 * x1 - 2 * APSE_CX).max(0);
    let tdy0 = 2 * y0 - (2 * APSE_CY - 1);
    let tdy1 = 2 * y1 - (2 * APSE_CY - 1);
    let tdy_min_abs = if tdy0 <= 0 && tdy1 >= 0 {
        0
    } else {
        tdy0.abs().min(tdy1.abs())
    };
    let tdy_max_abs = tdy0.abs().max(tdy1.abs());
    let r_min = ((tdx_min * tdx_min + tdy_min_abs * tdy_min_abs) as u32).isqrt() as i32;
    let r_max = ((tdx_max * tdx_max + tdy_max_abs * tdy_max_abs) as u32).isqrt() as i32 + 1;
    let p2 = 2 * pad;
    let mut mask = ZBandMask::EMPTY;

    if r_min < MAIN_ARCADE_A_LO + 16 {
        mask = mask.or(high_vault_band);
    }
    if r_min <= ROOF_PARAPET_HALF_W * 2 + p2 + 8 {
        mask = mask.or(band_mask(WALL_PLATE_Z - 4 - pad, ROOF_CREST_TOP_Z + pad));
    }
    if r_max >= MAIN_ARCADE_A_LO - p2 && r_min < MAIN_ARCADE_A_HI + p2 {
        mask = mask.or(full_ground).or(clerestory_band);
    }
    if r_max >= MAIN_ARCADE_A_HI - 8 && r_min < INNER_AISLE_A_HI {
        mask = mask.or(aisle_ceil).or(tribune_ceil);
    }
    if r_max >= INNER_AISLE_A_HI - p2 && r_min < INTER_ARCADE_A_HI + p2 {
        mask = mask
            .or(full_ground)
            .or(band_mask(GROUND_STORY_TOP_Z, TRIBUNE_ROOF_TOP_Z - 1 + pad));
    }
    if r_max >= INTER_ARCADE_A_HI && r_min < OUTER_AISLE_A_HI {
        mask = mask.or(aisle_ceil);
    }
    if r_max >= OUTER_AISLE_A_HI - p2 && r_min < OUTER_WALL_A_HI + p2 {
        mask = mask.or(full_ground);
    }
    let max_flyer_r = 2 * (FLYER_INNER_Y + BUTTRESS_MAX_D);
    if r_max >= 288 - p2 && r_min <= max_flyer_r + p2 {
        mask = mask.or(band_mask(0, PINNACLE_TOP_Z + pad));
    }
    mask
}

/// Conservative O(1) vertical occupancy bitmask (`z_bands` for `z >= 0` in exact `8`-voxel
/// brick steps, plus `touches_floor` for `z in -16..0`) over `[x0..=x1, y0..=y1]`.
pub fn cathedral_z_bands_for_xy_box(
    x0: i32,
    x1: i32,
    y0: i32,
    y1: i32,
    pad: i32,
) -> (ZBandMask, bool) {
    if x1 < CATHEDRAL_MIN[0] - pad
        || x0 > CATHEDRAL_MAX[0] + pad
        || y1 < CATHEDRAL_MIN[1] - pad
        || y0 > CATHEDRAL_MAX[1] + pad
    {
        return (ZBandMask::EMPTY, false);
    }

    let high_vault_band = band_mask(480 - pad, HIGH_EXTRADO_TOP_Z + pad);
    let clerestory_band = band_mask(GROUND_STORY_TOP_Z, HIGH_EXTRADO_TOP_Z + pad);
    let (sac_mask, sac_floor) = sacristy_z_bands(x0, x1, y0, y1, pad);
    let touches_floor = (x1 >= WEST_OUTER_X && y1 >= -548 && y0 <= 548) || sac_floor;
    let mut mask = sac_mask;

    if x0 < WEST_MASSIF_END_X + pad
        && x1 >= WEST_OUTER_X - 24 - pad
        && y1 >= SOUTH_TOWER_Y_LO - 24 - pad
        && y0 < NORTH_TOWER_Y_HI + 24 + pad
    {
        let on_towers = y0 < SOUTH_TOWER_Y_HI + 8 + pad || y1 >= NORTH_TOWER_Y_LO - 8 - pad;
        if on_towers {
            mask = mask.or(band_mask(0, TOURELLE_TOP_Z + 2 + pad));
        }
        if x0 < 108 + pad {
            mask = mask.or(band_mask(0, 960 + pad));
        } else if x0 < 126 + pad {
            mask = mask.or(band_mask(0, 200 + pad));
        }
    }

    if x1 >= 1296 - pad && x0 < 1548 + pad && y1 >= -108 - pad && y0 < 108 + pad {
        mask = mask.or(band_mask(0, 18 + pad));
    }

    if x1 >= CROSSING_START_X - 28 - pad && x0 < CROSSING_END_X + 28 + pad {
        let min_ay = if y0 <= 0 && y1 >= 0 {
            0
        } else {
            y0.abs().min(y1.abs())
        };
        let max_ay = y0.abs().max(y1.abs());
        if min_ay < TRANSEPT_INNER_Y + pad {
            mask = mask.or(high_vault_band);
        }
        if x1 >= CROSSING_MID_X - TRANSEPT_PARAPET_HALF_W - pad
            && x0 <= CROSSING_MID_X + TRANSEPT_PARAPET_HALF_W + pad
            && min_ay < TRANSEPT_INNER_Y + 18 + pad
        {
            mask = mask.or(band_mask(WALL_PLATE_Z - 4 - pad, ROOF_CREST_TOP_Z + pad));
        }
        if x1 >= CROSSING_MID_X - FLECHE_MAX_HALF_EXTENT - pad
            && x0 <= CROSSING_MID_X + FLECHE_MAX_HALF_EXTENT + pad
            && min_ay <= FLECHE_MAX_HALF_EXTENT + pad
        {
            mask = mask.or(band_mask(WALL_PLATE_Z - pad, FLECHE_TOP_Z + pad));
        }
        let on_transept_flank = x0 < CROSSING_START_X + pad || x1 >= CROSSING_END_X - pad;
        if on_transept_flank
            && max_ay >= MAIN_ARCADE_A_HI / 2 - pad
            && min_ay < TRANSEPT_INNER_Y + pad
        {
            mask = mask.or(clerestory_band);
        }
        if max_ay >= CHAPEL_CLEAR_A_HI / 2 - pad && min_ay <= TRANSEPT_OUTER_Y + 16 + pad {
            mask = mask.or(band_mask(0, TRANSEPT_GABLE_STATUE_TOP_Z + pad));
        }
    }

    if x1 >= WEST_INNER_X && x0 < CHOIR_END_X {
        mask = mask.or(straight_z_bands(x0, x1, y0, y1, pad));
    }
    if x1 >= APSE_CX - pad {
        mask = mask.or(apse_z_bands(x0, x1, y0, y1, pad));
    }

    (mask, touches_floor)
}
