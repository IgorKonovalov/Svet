//! Open chair-free diagonal black-and-white marble checkerboard paving (`damier noir et blanc`)
//! framed by pale dressed-stone pier-plinth border strips across the Nave, Crossing, Transepts,
//! Aisles, Choir and Ambulatory (`Plan 0223 Phase 1`).

use crate::Rows;
use crate::bays::inside_cathedral_footprint;
use crate::plan::{
    APSE_CY, CHOIR_END_X, CROSSING_END_X, CROSSING_START_X, TRANSEPT_INNER_Y, WEST_INNER_X,
    WEST_OUTER_X, apse_two_r, two_dy,
};
use crate::sacristy::sacristy_floor_at;
use svet_world::MaterialId;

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
