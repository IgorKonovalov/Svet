//! Ground-story cathedral shell evaluator, West Massif lower tower foundations, Transept
//! perimeter walls, paved interior stone floor and per-brick horizontal/vertical bitmask
//! early-out index (`Plan 0177 Phase 2`).

use crate::Rows;
use crate::chapels::{chevet_chapel_at, straight_chapel_at};
use crate::piers::{apse_piers_and_ambulatory_at, straight_piers_and_aisles_at};
use crate::plan::{
    APSE_CX, APSE_CY, ARCADE_SPRING_Z, CATHEDRAL_MAX, CATHEDRAL_MIN, CENTRAL_PORTAL_Y,
    CHAPEL_CLEAR_A_HI, CHAPEL_WALL_A_HI, CHOIR_END_X, CHOIR_START_X, CROSSING_END_X,
    CROSSING_START_X, GROUND_STORY_TOP_Z, INNER_AISLE_A_HI, INTER_ARCADE_A_HI, MAIN_ARCADE_A_HI,
    MAIN_ARCADE_A_LO, NAVE_END_X, NAVE_START_X, NORTH_PORTAL_Y, NORTH_TOWER_Y_HI, NORTH_TOWER_Y_LO,
    OUTER_AISLE_A_HI, OUTER_WALL_A_HI, PIER_XS, SOUTH_PORTAL_Y, SOUTH_TOWER_Y_HI, SOUTH_TOWER_Y_LO,
    TRANSEPT_INNER_Y, TRANSEPT_OUTER_Y, WEST_INNER_X, WEST_MASSIF_END_X, WEST_OUTER_X, apse_two_r,
    two_dy,
};
use svet_world::{AIR, MaterialId};

/// Vertical band height in `5 cm` voxels represented by one bit of `z_bands: u64`
/// (`64 * 24 = 1,536` voxels = `76.8 m`, covering the entire `69 m` West Towers).
pub const Z_BAND_STEP: i32 = 24;

/// Converts an inclusive vertical interval `[z_lo, z_hi]` (`z >= 0`) into a 64-bit band mask.
#[inline]
pub const fn band_mask(z_lo: i32, z_hi: i32) -> u64 {
    if z_hi < 0 || z_lo > z_hi {
        return 0;
    }
    let b0 = (if z_lo < 0 { 0 } else { z_lo } / Z_BAND_STEP) as u32;
    let b1 = (z_hi / Z_BAND_STEP) as u32;
    if b0 >= 64 {
        return 0;
    }
    let hi = if b1 >= 63 { 63 } else { b1 };
    let width = hi - b0 + 1;
    if width >= 64 {
        u64::MAX
    } else {
        ((1u64 << width) - 1) << b0
    }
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

/// Evaluates the Gothic paved limestone floor (`z in -16..0`) inside the cathedral footprint.
#[inline]
pub fn cathedral_floor_at(x: i32, y: i32, z: i32, rows: &Rows) -> Option<MaterialId> {
    if !(-16..0).contains(&z) || !inside_cathedral_footprint(x, y) {
        return None;
    }
    // Outside the West Front wall (`x < 0`), yield to the stepped ashlar podium in `island.rs`
    // so the three `10 cm` Parvis threshold steps remain smooth.
    if x < WEST_OUTER_X {
        return None;
    }
    if z < -3 {
        return Some(rows.plinth);
    }
    // Diagonal Lutetian limestone + pale trim checker paving across the nave, choir and chapels.
    let u = (x + y).div_euclid(18);
    let v = (x - y).div_euclid(18);
    Some(if (u + v) & 1 == 0 {
        rows.ashlar
    } else {
        rows.trim
    })
}

/// Evaluates one of the three deeply splayed Gothic West Portals through `x in [-16, 40)`.
#[inline]
fn west_portal_carve(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    let portals = [
        (SOUTH_PORTAL_Y, 30, 122), // Portal of St. Anne (60 vox = 3.00 m clear width)
        (CENTRAL_PORTAL_Y, 38, 140), // Portal of the Last Judgment (76 vox = 3.80 m clear width)
        (NORTH_PORTAL_Y, 34, 128), // Portal of the Virgin (68 vox = 3.40 m clear width)
    ];
    for (py, clear_half, crown_z) in portals {
        let dy = (y - py).abs();
        // Outward funnel splay widening by `1` voxel for every `2` voxels toward the Parvis (`x <= 28`).
        let splay = ((32 - x).clamp(0, 48)) / 2;
        let splay_half = clear_half + splay - pad;
        if dy <= splay_half + 10 {
            let spring_z = 86;
            let rise = crown_z + splay / 2 - spring_z;
            let t = (dy.clamp(0, splay_half.max(1)) * 256) / splay_half.max(1);
            let arch_z = crown_z + splay / 2 - ((t * (256 + t)) * rise) / (256 * 512) - pad;
            if dy < splay_half && z < arch_z {
                // Sculpted recessed tympanum relief above doorway lintel (`z >= 88`, `x >= 20`)
                // while keeping `z in 0..88` (`4.40 m` tall!) 100% open across all three portals.
                if z >= 92 && (22..34).contains(&x) && dy < clear_half {
                    return Some(rows.trim);
                }
                return Some(AIR);
            }
            if dy <= splay_half + 8 && z < arch_z + 12 {
                // Stepped Gothic archivolt orders and colonnette jambs in pale dressed stone.
                return Some(rows.trim);
            }
        }
    }
    None
}

/// Evaluates the West Massif ground story (`x in [-16, 296)`, `z in [0, 236 + pad)`):
/// unequal North (`288` vox) and South (`256` vox) West Tower bases, four facade buttresses,
/// triple splayed West Portals, vaulted tower narthex chambers and North Tower stair vestibule.
pub fn west_massif_ground_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    let top_z = GROUND_STORY_TOP_Z + pad;
    if !(WEST_OUTER_X - 16..WEST_MASSIF_END_X).contains(&x)
        || !(SOUTH_TOWER_Y_LO - 16..NORTH_TOWER_Y_HI + 16).contains(&y)
        || !(0..top_z).contains(&z)
    {
        return None;
    }

    // Four projecting West Facade buttress piers (`x in [-16, 0)`).
    if x < WEST_OUTER_X {
        let on_buttress = (-384..-336).contains(&y)
            || (-152..-112).contains(&y)
            || (112..156).contains(&y)
            || (364..416).contains(&y);
        if !on_buttress {
            return None;
        }
        if let Some(m) = west_portal_carve(x, y, z, pad, rows) {
            return Some(m);
        }
        return Some(if z < 24 { rows.plinth } else { rows.ashlar });
    }

    // Main West Front wall (`x in [0, 40)`), spanning South Tower `[-376, -120)`, Central Bay
    // `[-120, 120)`, and wider North Tower `[120, 408)`.
    if !(SOUTH_TOWER_Y_LO - pad..NORTH_TOWER_Y_HI + pad).contains(&y) {
        return None;
    }
    if x < WEST_INNER_X {
        if let Some(m) = west_portal_carve(x, y, z, pad, rows) {
            return Some(m);
        }
        return Some(if z < 24 {
            rows.plinth
        } else if (24..28).contains(&z) || z >= GROUND_STORY_TOP_Z - 5 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    // Interior of West Massif (`x in [40, 296)`):
    // Central Nave / Narthex (`y in [-120, 120)`) stays open (`240` voxels clear!), handled by `piers.rs`.
    if (SOUTH_TOWER_Y_HI..NORTH_TOWER_Y_LO).contains(&y) {
        return None;
    }

    // Outer North (`y >= 380`) and South (`y < -348`) tower flank walls (`28` voxels thick),
    // keeping the North Tower stairwell chamber (`x in [96, 224)`, `y in [312, 384)`) enclosed
    // with an open ground-floor entrance doorway at `y in [304, 320)`, `x in [144, 176)`.
    if y < SOUTH_TOWER_Y_LO + 28 + pad || y >= NORTH_TOWER_Y_HI - 24 - pad {
        return Some(if z < 24 { rows.plinth } else { rows.ashlar });
    }

    // Eastern wall of West Towers (`x in [272, 296)`), pierced by tall pointed arches connecting
    // the tower narthex chambers straight into the Inner Aisles (`|two_dy| in 312..464`) and
    // Outer Aisles (`|two_dy| in 544..696`).
    if x >= WEST_MASSIF_END_X - 24 - pad {
        let a = two_dy(x, y).abs();
        let in_inner_open = (316..460).contains(&a) && z < 196 - pad;
        let in_outer_open = (548..688).contains(&a) && z < 188 - pad;
        if in_inner_open || in_outer_open {
            return Some(AIR);
        }
        return Some(if z < 24 { rows.plinth } else { rows.ashlar });
    }

    // Vaulted ceiling / tribune floor deck over the North and South Tower ground chambers (`z >= 214`).
    // Leave the North Tower spiral stair shaft (`x in [104, 216)`, `y in [316, 384)`) open upward
    // so Phase 3's stair climbs cleanly through `z = 236` up to `z = 920`!
    let in_stair_well = (104..216).contains(&x) && (316..384).contains(&y);
    if !in_stair_well && z >= 216 - pad {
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
    let top_z = GROUND_STORY_TOP_Z + pad;
    if !(CROSSING_START_X - 24 - pad..CROSSING_END_X + 24 + pad).contains(&x)
        || !(0..top_z).contains(&z)
    {
        return None;
    }
    let ay = y.abs();
    if ay < CHAPEL_CLEAR_A_HI / 2 - pad || ay >= TRANSEPT_OUTER_Y + 16 + pad {
        return None;
    }

    // Projecting North and South Transept facade walls (`|y| in [504, 532)`) with central
    // Transept portals (`x in [1,386, 1,446)`, `60` voxels wide x `104` voxels tall) and
    // four corner stair buttresses.
    let on_corner = ((CROSSING_START_X - 24..CROSSING_START_X + 8).contains(&x)
        || (CROSSING_END_X - 8..CROSSING_END_X + 24).contains(&x))
        && ay >= CHAPEL_CLEAR_A_HI / 2;
    if on_corner {
        return Some(if z < 24 { rows.plinth } else { rows.ashlar });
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
        return Some(if z < 24 {
            rows.plinth
        } else if z >= GROUND_STORY_TOP_Z - 5 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    // East/West Transept return walls projecting between the outer chapel wall and Transept facade.
    if ay < TRANSEPT_OUTER_Y + pad
        && ((CROSSING_START_X - 24 - pad..CROSSING_START_X).contains(&x)
            || (CROSSING_END_X..CROSSING_END_X + 24 + pad).contains(&x))
    {
        return Some(if z < 24 { rows.plinth } else { rows.ashlar });
    }

    None
}

/// Evaluates the complete Phase 2 cathedral masonry shell at `(x, y, z)` (`pad = 0` for exact
/// `5 cm` chunks, `pad = cell_edge / 2` for coarse clip levels `1..3`), returning `None`
/// outside the cathedral so [`crate::island::SiteColumn`] supplies the surrounding basin.
pub fn cathedral_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if x < CATHEDRAL_MIN[0] - pad
        || x > CATHEDRAL_MAX[0] + pad
        || y < CATHEDRAL_MIN[1] - pad
        || y > CATHEDRAL_MAX[1] + pad
        || z > GROUND_STORY_TOP_Z + pad
    {
        return None;
    }
    if z < 0 {
        return cathedral_floor_at(x, y, z, rows);
    }

    if let Some(m) = west_massif_ground_at(x, y, z, pad, rows) {
        return Some(m);
    }
    if let Some(m) = transept_ground_at(x, y, z, pad, rows) {
        return Some(m);
    }

    if x < CHOIR_END_X {
        let tdy = two_dy(x, y);
        let a = tdy.abs();
        if let Some(m) = straight_piers_and_aisles_at(x, tdy, a, z, pad, rows) {
            return Some(m);
        }
        if let Some(m) = straight_chapel_at(x, a, z, pad, rows, false) {
            return Some(m);
        }
    } else {
        let tr = apse_two_r(x, y);
        if let Some(m) = apse_piers_and_ambulatory_at(x, y, tr, z, pad, rows) {
            return Some(m);
        }
        if let Some(m) = chevet_chapel_at(x, y, tr, z, pad, rows, false) {
            return Some(m);
        }
    }
    None
}

/// Conservative O(1) vertical occupancy bitmask (`z_bands` for `z >= 0` in `24`-voxel steps,
/// plus `touches_floor` for `z in -16..0`) over an XY axis-aligned rectangle `[x0..=x1, y0..=y1]`.
///
/// Precomputed once for each of the `64` horizontal `8 x 8` brick columns in a `64^3` chunk so
/// uniform interior air bricks (nave, crossing, aisles, chapels, arcade openings) and sky/earth
/// bricks early-out immediately as `Brick::Uniform` without per-voxel CSG calls.
pub fn cathedral_z_bands_for_xy_box(x0: i32, x1: i32, y0: i32, y1: i32, pad: i32) -> (u64, bool) {
    if x1 < CATHEDRAL_MIN[0] - pad
        || x0 > CATHEDRAL_MAX[0] + pad
        || y1 < CATHEDRAL_MIN[1] - pad
        || y0 > CATHEDRAL_MAX[1] + pad
    {
        return (0, false);
    }

    let top = GROUND_STORY_TOP_Z + pad;
    let full_ground = band_mask(0, top);
    let ceiling_band = band_mask(200 - pad, top);
    let arcade_band = band_mask(ARCADE_SPRING_Z - pad, top);
    let touches_floor = x1 >= WEST_OUTER_X && y1 >= -548 && y0 <= 548;

    let mut mask = 0u64;

    // 1. West Massif (`x in [-16, 296)`): full ground height on towers and West Front wall;
    // open central nave (`y in [-119, 119]`, `x >= 40`) carries zero solid above `z = 0` in Phase 2!
    if x0 < WEST_MASSIF_END_X + pad && x1 >= WEST_OUTER_X - 16 - pad {
        let on_west_wall = x0 < WEST_INNER_X + pad;
        let on_towers = y0 < SOUTH_TOWER_Y_HI + pad || y1 >= NORTH_TOWER_Y_LO - pad;
        if (on_west_wall || on_towers)
            && y1 >= SOUTH_TOWER_Y_LO - 16 - pad
            && y0 < NORTH_TOWER_Y_HI + 16 + pad
        {
            mask |= full_ground;
        }
    }

    // 2. Transept projecting facades & corner piers (`x in [1,252, 1,580)`).
    if x1 >= CROSSING_START_X - 24 - pad && x0 < CROSSING_END_X + 24 + pad {
        let max_ay = y0.abs().max(y1.abs());
        if max_ay >= CHAPEL_CLEAR_A_HI / 2 - pad
            && y0.abs().min(y1.abs()) <= TRANSEPT_OUTER_Y + 16 + pad
        {
            mask |= full_ground;
        }
    }

    // 3. Straight Nave and Choir (`x in [40, 2,126)`): tight transverse `a` & pier-station culling.
    if x1 >= WEST_INNER_X && x0 < CHOIR_END_X {
        // Conservative transverse `[a_min, a_max]` across the XY box accounting for bent choir centerline.
        let cy_a = crate::plan::centerline_y(x0);
        let cy_b = crate::plan::centerline_y(x1);
        let cy_lo = cy_a.min(cy_b);
        let cy_hi = cy_a.max(cy_b);
        let tdy_min = 2 * (y0 - cy_hi) + 1;
        let tdy_max = 2 * (y1 - cy_lo) + 1;
        let a_min = if tdy_min <= 0 && tdy_max >= 0 {
            0
        } else {
            tdy_min.abs().min(tdy_max.abs())
        };
        let a_max = tdy_min.abs().max(tdy_max.abs());
        let p2 = 2 * pad;

        let near_pier = PIER_XS
            .iter()
            .any(|&px| x1 >= px - 16 - pad && x0 <= px + 16 + pad);

        // Main arcade (`240..296`) and intermediate arcade (`480..528`).
        let hits_main = a_max >= MAIN_ARCADE_A_LO - p2 && a_min < MAIN_ARCADE_A_HI + p2;
        let hits_inter = x1 >= WEST_MASSIF_END_X
            && a_max >= INNER_AISLE_A_HI - p2
            && a_min < INTER_ARCADE_A_HI + p2;
        if hits_main || hits_inter {
            mask |= if near_pier { full_ground } else { arcade_band };
        }

        // Crossing compound pier extra projection (`a < 304`).
        let near_crossing_pier = [CROSSING_START_X, CROSSING_END_X]
            .into_iter()
            .any(|cx| x1 >= cx - 16 - pad && x0 <= cx + 16 + pad);
        if near_crossing_pier && a_max >= MAIN_ARCADE_A_LO - p2 && a_min < MAIN_ARCADE_A_HI + 8 + p2
        {
            mask |= full_ground;
        }

        // Inner and outer aisle vaulted ceilings (`z >= 200`, outside open Crossing `1,276..1,556`).
        let outside_crossing = x0 < CROSSING_START_X || x1 >= CROSSING_END_X;
        if x1 >= WEST_MASSIF_END_X
            && outside_crossing
            && a_max >= MAIN_ARCADE_A_HI
            && a_min < OUTER_AISLE_A_HI
        {
            mask |= ceiling_band;
        }

        // Straight Nave & Choir chapels (`712..976`, outside West Massif & Crossing).
        let in_chapel_x =
            (x1 >= NAVE_START_X && x0 < NAVE_END_X) || (x1 >= CHOIR_START_X && x0 < CHOIR_END_X);
        if in_chapel_x && a_max >= OUTER_AISLE_A_HI - p2 && a_min < OUTER_WALL_A_HI + p2 {
            // Threshold wall (`712..752`), outer wall (`928..976`), or transverse partitions need
            // full ground height; pure chapel interior (`752..928` away from partitions) only ceiling!
            let hits_wall = a_min < CHAPEL_WALL_A_HI + p2 || a_max >= CHAPEL_CLEAR_A_HI - p2;
            let near_partition = near_pier
                || (x0 - NAVE_START_X).abs() <= 12
                || (x1 - NAVE_END_X).abs() <= 12
                || (x0 - CHOIR_START_X).abs() <= 12
                || (x1 - CHOIR_END_X).abs() <= 12;
            mask |= if hits_wall || near_partition {
                full_ground
            } else {
                ceiling_band
            };
        }
    }

    // 4. Semicircular Apse, Double Ambulatory & 13 Radiating Chevet Chapels (`x >= 2,126`).
    if x1 >= APSE_CX {
        let cx_lo = x0.max(APSE_CX);
        let tdx_min = 2 * cx_lo - 2 * APSE_CX;
        let tdx_max = 2 * x1 - 2 * APSE_CX;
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

        if r_min < OUTER_WALL_A_HI + p2 {
            // Apse clear hemicycle (`r_max < 240 - p2`) stays completely open (`mask |= 0`).
            if r_max >= MAIN_ARCADE_A_LO - p2 && r_min < MAIN_ARCADE_A_HI + p2 {
                mask |= full_ground;
            }
            if r_max >= MAIN_ARCADE_A_HI && r_min < INNER_AISLE_A_HI {
                mask |= ceiling_band;
            }
            if r_max >= INNER_AISLE_A_HI - p2 && r_min < INTER_ARCADE_A_HI + p2 {
                mask |= full_ground;
            }
            if r_max >= INTER_AISLE_HI_ALIAS && r_min < OUTER_AISLE_A_HI {
                mask |= ceiling_band;
            }
            if r_max >= OUTER_AISLE_A_HI - p2 && r_min < OUTER_WALL_A_HI + p2 {
                mask |= full_ground;
            }
        }
    }

    (mask, touches_floor)
}

const INTER_AISLE_HI_ALIAS: i32 = INTER_ARCADE_A_HI;
