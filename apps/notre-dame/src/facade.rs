//! West Facade upper stories (*Galerie des Rois*, `12.9 m` West Rose story, *Grande Galerie*
//! open colonnade, `46.0 m` walkable *Galerie des Chimeres*, and unequal `69.0 m` North/South
//! Bell-Chamber Towers with slate *abat-sons* louvers), North/South Transept Rose gables, and
//! the O(1) walkable North Tower helical staircase (`z = 0..920`, `Plan 0177 Phase 3`).

use crate::Rows;
use crate::glass::{LANCET_GRID_H, LANCET_GRID_W, RoseKind, lancet_glass_at};
use crate::plan::{
    CHIMERA_GALLERY_Z, CROSSING_END_X, CROSSING_MID_X, CROSSING_START_X, GROUND_STORY_TOP_Z,
    NORTH_TOWER_Y_HI, NORTH_TOWER_Y_LO, SOUTH_TOWER_Y_HI, SOUTH_TOWER_Y_LO, TOWER_TOP_Z,
    TRANSEPT_INNER_Y, TRANSEPT_OUTER_Y, VAULT_CROWN_Z, WEST_INNER_X, WEST_MASSIF_END_X,
    WEST_OUTER_X,
};
use crate::tracery::{ROSE_CENTER_Z, rose_tracery_at};
use svet_world::{AIR, MaterialId};

/// Outer box `[x_lo, x_hi) x [y_lo, y_hi)` of the dedicated North Tower helical stairwell
/// inside the `288`-voxel wide North Tower (`[120, 408)`).
pub const STAIR_X_LO: i32 = 84;
pub const STAIR_X_HI: i32 = 220;
pub const STAIR_Y_LO: i32 = 264;
pub const STAIR_Y_HI: i32 = 400;
/// Top roof cap of the North Tower stair turret (`z = 1,012`, clearing `z = 920` doorway by `4.6 m`).
pub const STAIR_TOP_Z: i32 = 1012;
/// Vertical rise of one full `360 deg` helical revolution around the central stone newel (`4.80 m`).
pub const STAIR_TURN_Z: i32 = 96;

/// Evaluates the walkable North Tower helical stone staircase (`x in [84, 220)`, `y in [264, 400)`,
/// `z in [0, 1,012)`), ascending smoothly in `40`-voxel (`2.00 m`) flights with `3`-voxel (`15 cm`)
/// risers and `84`-voxel (`4.20 m`) headroom from the ground entrance (`z = 0`, `y = 264`,
/// `x in [100, 132)`) to the top Chimera Gallery exit doorway (`z = 920`, `x = 84`, `y in [352, 384)`).
pub fn north_tower_stair_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if !(STAIR_X_LO..STAIR_X_HI).contains(&x)
        || !(STAIR_Y_LO..STAIR_Y_HI).contains(&y)
        || !(0..STAIR_TOP_Z + pad).contains(&z)
    {
        return None;
    }

    // Coarse clip levels treat the enclosed turret inside the North Tower as solid stone.
    if pad > 0 {
        return Some(rows.ashlar);
    }

    // Turret roof vault (`z >= 996`).
    if z >= 996 {
        return Some(if z >= 1008 { rows.trim } else { rows.ashlar });
    }

    // Ground-floor entrance doorway (`y in [264, 276)`, `x in [100, 132)`, `z in [0, 72)`)
    // opening straight from the North Tower ground chamber onto the SW landing (`z = 0`).
    if (264..276).contains(&y) && (100..132).contains(&x) && (0..72).contains(&z) {
        return Some(AIR);
    }

    // Top Chimera Gallery exit doorway (`x in [84, 96)`, `y in [352, 384)`, `z in [920, 988)`)
    // opening level at `z = 920` (`46.0 m`) onto the Chimera Gallery terrace (`x in [24, 84)`).
    if (84..96).contains(&x) && (352..384).contains(&y) && (CHIMERA_GALLERY_Z..988).contains(&z) {
        return Some(AIR);
    }

    // Narrow Gothic slit windows along the north outer wall admitting daylight onto landings.
    if y >= 388
        && (146..158).contains(&x)
        && (z.rem_euclid(STAIR_TURN_Z) >= 56 && z.rem_euclid(STAIR_TURN_Z) < 84)
    {
        return Some(AIR);
    }

    // 12-voxel stairwell perimeter enclosure walls (`[84..96]` / `[208..220]` x, `[264..276]` / `[388..400]` y).
    if !(96..208).contains(&x) || !(276..388).contains(&y) {
        return Some(if z < 24 { rows.plinth } else { rows.ashlar });
    }

    // Central `32 x 32` (`1.60 x 1.60 m`) solid limestone newel pier (`[136, 168) x [316, 348)`).
    if (136..168).contains(&x) && (316..348).contains(&y) {
        return Some(if z % 24 < 3 { rows.trim } else { rows.ashlar });
    }

    // Map `(x, y)` in the `40`-voxel wide ring around the newel to `(segment_idx 0..8, local_rise)`:
    // 0: SW landing (0), 1: South flight (+3..+24), 2: SE landing (+24), 3: East flight (+27..+48),
    // 4: NE landing (+48), 5: North flight (+51..+72), 6: NW landing (+72), 7: West flight (+75..+96).
    let (seg, offset) = if y < 316 {
        if x < 136 {
            (0, 0)
        } else if x < 168 {
            let step = (x - 136) / 4; // 0..8
            (1, (step + 1) * 3)
        } else {
            (2, 24)
        }
    } else if y < 348 {
        if x >= 168 {
            let step = (y - 316) / 4; // 0..8
            (3, 24 + (step + 1) * 3)
        } else {
            let step = (347 - y) / 4; // 0..8
            (7, 72 + (step + 1) * 3)
        }
    } else if x >= 168 {
        (4, 48)
    } else if x >= 136 {
        let step = (167 - x) / 4; // 0..8
        (5, 48 + (step + 1) * 3)
    } else {
        (6, 72)
    };

    // Check adjacent helical turns `k` (`0..=9`). On final turn `k = 9` (`base = 864`), segment 5
    // (North flight) eases `912 -> 920` onto segment 6 (NW top landing at exact `tread_z = 920`),
    // and segment 7 does not exist so the top landing stays open overhead up to `z = 996`.
    let k_guess = ((z + 12).div_euclid(STAIR_TURN_Z)).clamp(0, 9);
    for k in [k_guess - 1, k_guess, k_guess + 1] {
        if !(0..=9).contains(&k) {
            continue;
        }
        if k == 9 && seg == 7 {
            continue;
        }
        let tread_z = if k == 9 && seg == 5 {
            let step = (167 - x) / 4;
            (912 + (step + 1) * 2).min(CHIMERA_GALLERY_Z)
        } else if k == 9 && seg == 6 {
            CHIMERA_GALLERY_Z
        } else {
            k * STAIR_TURN_Z + offset
        };
        // At `k = 0, seg = 0` (`tread_z = 0`), floor `z < 0` already supports the player.
        if tread_z > 0 && z >= tread_z - 12 && z < tread_z {
            return Some(if z >= tread_z - 2 {
                rows.trim
            } else {
                rows.ashlar
            });
        }
    }

    Some(AIR)
}

/// Evaluates a twin pointed Gothic belfry louver opening (`z in [968, 1296)`) on any of the
/// four faces of the North or South Bell-Chamber Towers (`z in [920, 1,380]`).
#[inline]
fn belfry_opening_at(
    u_face: i32,
    half_face: i32,
    depth: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if !(964..1300).contains(&z) {
        return None;
    }
    let lancet_gap = half_face / 2;
    let lancet_half = (half_face / 2 - 14).max(16);
    let lu = (u_face.abs() - lancet_gap).abs();
    if lu > lancet_half + 6 {
        return None;
    }
    let t = (lu.clamp(0, lancet_half) * 256) / lancet_half;
    let arch_z = 1292 - ((t * (256 + t)) * 56) / (256 * 512);
    if z >= arch_z + 6 {
        return None;
    }
    if lu >= lancet_half - pad || z >= arch_z - pad || z < 970 + pad {
        return Some(rows.trim);
    }
    // Stepped archivolt splay in outer `10` voxels, recessed inclined dark `rows.slate`
    // sound-louvers (*abat-sons*) inside `depth >= 10` (`AIR` gaps between slats at `pad == 0`).
    if depth < 10 {
        return Some(if pad > 0 { rows.slate } else { AIR });
    }
    if pad == 0 && (z + depth).rem_euclid(12) >= 6 {
        return Some(AIR);
    }
    Some(rows.slate)
}

/// Evaluates one of the two unequal `69.0 m` (`z = 1,380`) Bell-Chamber Towers above the
/// `46.0 m` (`z = 920`) Chimera Gallery (`South: y in [-376, -132)`, `North: y in [+132, +408)`).
fn upper_bell_tower_at(
    x: i32,
    y: i32,
    y_lo: i32,
    y_hi: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let x_hi = WEST_MASSIF_END_X - 8; // 288 (`14.40 m` square/rectangular belfry depth)
    if !(WEST_OUTER_X - 8 - pad..x_hi + pad).contains(&x)
        || !(y_lo - pad..y_hi + pad).contains(&y)
        || !(CHIMERA_GALLERY_Z..=TOWER_TOP_Z + pad).contains(&z)
    {
        return None;
    }

    // Open vaulted Chimera Gallery western loggia walkway (`x in [24, 84)`, `z in [920, 988)`)
    // running continuously from the North Tower stair exit (`y = 388`), through the inner tower
    // wall onto the open central Chimera Gallery bridge (`y in [-132, +132)`), and into the
    // South Tower gallery (`y = -356`)!
    let loggia_y = if y_lo > 0 {
        y_lo..y_hi - 20
    } else {
        y_lo + 20..y_hi
    };
    if pad == 0
        && (24..84).contains(&x)
        && loggia_y.contains(&y)
        && (CHIMERA_GALLERY_Z..988).contains(&z)
    {
        return Some(AIR);
    }
    // Western pierced balustrade gallery looking over the Parvis at `z in [920, 988)`:
    if pad == 0 && (0..24).contains(&x) && (y_lo + 28..y_hi - 28).contains(&y) {
        if (944..984).contains(&z) && y.rem_euclid(24) >= 6 {
            return Some(AIR);
        }
        if (924..940).contains(&z) && (10..24).contains(&x) {
            return Some(AIR);
        }
    }

    // Projecting corner buttress shafts (`x < 0` on West Front corners).
    if x < WEST_OUTER_X {
        let on_butt = y < y_lo + 36 + pad || y >= y_hi - 36 - pad;
        return on_butt.then_some(if z >= 1320 { rows.trim } else { rows.ashlar });
    }

    let dx_w = x - WEST_OUTER_X;
    let dx_e = (x_hi - 1) - x;
    let dy_s = y - y_lo;
    let dy_n = (y_hi - 1) - y;
    let edge_d = dx_w.min(dx_e).min(dy_s).min(dy_n);

    // Flat tower roof terrace (`z in [1336, 1352)`) and pierced Gothic crown balustrade
    // reaching exact `TOWER_TOP_Z = 1,380` (`69.00 m`) on all four perimeter edges!
    if z >= 1352 {
        if edge_d < 14 + pad {
            if pad == 0 && (1358..1374).contains(&z) {
                let along = if dx_w.min(dx_e) < dy_s.min(dy_n) {
                    y
                } else {
                    x
                };
                if along.rem_euclid(16) >= 6 && (3..=11).contains(&edge_d) {
                    return Some(AIR);
                }
            }
            return Some(rows.trim);
        }
        return Some(AIR);
    }
    if z >= 1332 {
        // Projecting gargoyle cornice (`1332..1352`) and stone roof slab.
        return Some(if edge_d < 12 || z < 1340 {
            rows.trim
        } else {
            rows.plinth
        });
    }

    // Hollow stone belfry chamber inside `26`-voxel thick perimeter walls (`edge_d >= 26`).
    let wall_t = 26 + pad;
    if edge_d >= wall_t {
        return Some(AIR);
    }

    // Twin belfry lancet openings + slate louvers on all four faces (`West, East, South, North`).
    let y_mid = (y_lo + y_hi) / 2;
    let half_y = (y_hi - y_lo) / 2;
    let x_mid = x_hi / 2;
    let half_x = x_hi / 2;
    let (u_face, half_face) = if edge_d == dx_w || edge_d == dx_e {
        (y - y_mid, half_y - 24)
    } else {
        (x - x_mid, half_x - 24)
    };
    if (dx_w.min(dx_e) >= 22 || dy_s.min(dy_n) >= 22)
        && let Some(m) = belfry_opening_at(u_face, half_face, edge_d, z, pad, rows)
    {
        return Some(m);
    }

    // Molded stringcourses & corner buttress pilasters.
    let on_corner = (dx_w < 32 || dx_e < 32) && (dy_s < 32 || dy_n < 32);
    if (956..964).contains(&z) || (1312..1322).contains(&z) || (on_corner && edge_d < 6) {
        return Some(rows.trim);
    }
    Some(rows.ashlar)
}

/// Evaluates the upper West Front (`x in [-16, 296)`, `z in [236, 1,380]`):
/// Gallery of Kings (`236..336`), `12.9 m` West Rose story (`336..652`), *Grande Galerie*
/// open colonnade (`652..920`), walkable `46.0 m` Chimera Gallery (`z = 920`), and unequal
/// `69.0 m` (`z = 1,380`) North & South Bell-Chamber Towers.
pub fn west_facade_upper_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    // Dedicated North Tower helical stairwell (`z = 0..1012`) takes precedence across its box.
    if let Some(m) = north_tower_stair_at(x, y, z, pad, rows) {
        return Some(m);
    }

    if z < GROUND_STORY_TOP_Z
        || z > TOWER_TOP_Z + pad
        || !(WEST_OUTER_X - 14 - pad..WEST_MASSIF_END_X + pad).contains(&x)
        || !(SOUTH_TOWER_Y_LO - 12 - pad..NORTH_TOWER_Y_HI + 12 + pad).contains(&y)
    {
        return None;
    }

    // 1. Above `z = 920` (`46.0 m`): Twin unequal Bell-Chamber Towers + central Chimera Gallery bridge parapet!
    if z >= CHIMERA_GALLERY_Z {
        if y < -132 + pad {
            return upper_bell_tower_at(x, y, SOUTH_TOWER_Y_LO, -132, z, pad, rows);
        }
        if y >= 132 - pad {
            return upper_bell_tower_at(x, y, 132, NORTH_TOWER_Y_HI, z, pad, rows);
        }
        // Central open-air *Galerie des Chimeres* bridge (`y in [-132, +132)`):
        // West balustrade (`x in [4, 18)`) and East balustrade (`x in [82, 96)`), `z in [920, 946 + pad)`,
        // framing a wide `64`-voxel (`3.20 m`) open terrace walkway at `x in [18, 82), z = 920`!
        if z < 946 + pad && ((4 - pad..18 + pad).contains(&x) || (82 - pad..96 + pad).contains(&x))
        {
            if pad == 0 && (926..940).contains(&z) && y.rem_euclid(16) >= 6 {
                return Some(AIR);
            }
            return Some(rows.trim);
        }
        return None;
    }

    // 2. Projecting West Front buttress piers (`x in [-12, 0)`, `z in [236, 920)`).
    if x < WEST_OUTER_X {
        let on_butt = (-384..-336).contains(&y)
            || (-164..-132).contains(&y)
            || (132..166).contains(&y)
            || (364..416).contains(&y);
        if !on_butt {
            return None;
        }
        return Some(
            if (332..342).contains(&z) || (646..656).contains(&z) || z >= 910 {
                rows.trim
            } else {
                rows.ashlar
            },
        );
    }

    if !(SOUTH_TOWER_Y_LO - pad..NORTH_TOWER_Y_HI + pad).contains(&y) {
        return None;
    }

    // 3. `12.9 m` (`258`-voxel diameter, `r = 129`) West Rose Window centered at `(y = 0, z = 490)`
    // open all the way through the West Front wall (`x in [0, 48)`), untouched by flanking towers!
    if x < WEST_INNER_X + 8
        && let Some(m) = rose_tracery_at(
            RoseKind::West,
            y,
            z - ROSE_CENTER_Z,
            x,
            WEST_INNER_X,
            pad,
            rows,
        )
    {
        return Some(m);
    }

    // 4. *Galerie des Rois* (`z in [236, 336)`): `28` pointed royal statue niches across `x in [0, 40)`.
    if z < 336 {
        if x < WEST_INNER_X {
            if z >= 326 {
                return Some(rows.trim);
            }
            let niche = (y - SOUTH_TOWER_Y_LO).rem_euclid(28);
            if x < 12 && (244..318).contains(&z) {
                if !(4..25).contains(&niche) || z >= 310 {
                    return Some(rows.trim);
                }
                // Stylized royal statue silhouette inside each pointed niche (`x in [5, 12)`):
                if (6..12).contains(&x) && (9..19).contains(&niche) && z < 300 {
                    return Some(rows.trim);
                }
                return Some(if pad > 0 { rows.ashlar } else { AIR });
            }
            return Some(rows.ashlar);
        }
        // Behind West Wall (`x in [40, 296)`): Central Nave (`y in [-120, 120)`) stays open to `vaults.rs`!
        if (SOUTH_TOWER_Y_HI..NORTH_TOWER_Y_LO).contains(&y) {
            return None;
        }
        return tower_middle_chamber_at(x, y, z, pad, rows);
    }

    // 5. Rose Story (`z in [336, 652)`): Gallery of Kings open parapet + flanking tower lancet arcades.
    if z < 652 {
        if x < WEST_INNER_X {
            // Flanking tower facade twin pointed stained-glass lancets (`|y| >= 148`,
            // `z in [372, 616)`): recessed stone archivolt, slender central bar mullion, and
            // `2`-voxel `TRANSLUCENT` stained-glass glazing (`Plan 0179 Phase 5`).
            let tower_mid = if y < 0 { -256 } else { 272 };
            let tu = (y - tower_mid).abs();
            if y.abs() >= 148 && (372..616).contains(&z) && (10..86).contains(&tu) {
                let lu_signed = tu - 48;
                let lu = lu_signed.abs();
                let arch = 612 - (lu * 24) / 38;
                if z < arch {
                    if x < 10 {
                        return Some(if pad > 0 { rows.trim } else { AIR });
                    }
                    if x < 16 && (lu <= 2 + pad || z < 378 + pad || z >= arch - 4 - pad) {
                        return Some(rows.trim);
                    }
                    let on_glass = x == 12 || x == 13 || (pad > 0 && (x - 12).abs() <= pad);
                    if on_glass {
                        let u_px = ((lu_signed + 38) * i32::from(LANCET_GRID_W)) / 76;
                        let v_px = ((z - 372) * i32::from(LANCET_GRID_H)) / 240;
                        return Some(lancet_glass_at(u_px, v_px, false, rows));
                    }
                    return Some(if pad > 0 { rows.ashlar } else { AIR });
                }
                if x < 18 {
                    return Some(rows.trim);
                }
            }
            return Some(if !(352..644).contains(&z) {
                rows.trim
            } else {
                rows.ashlar
            });
        }
        // Central Nave (`y in [-128, 128)`) stays open behind `x = 40` so West Rose shines straight into Nave!
        if (-128..128).contains(&y) {
            return None;
        }
        return tower_middle_chamber_at(x, y, z, pad, rows);
    }

    // 6. *Grande Galerie* Open Colonnade (`z in [652, 896)`) & Walkable Chimera Gallery Deck (`z in [896, 920)`):
    if z >= 896 {
        // Solid continuous stone terrace deck (`z in [896, 920)`) across `x in [0, 96)` (central bridge)
        // and perimeter of both towers so `z = 920` (`46.0 m`) is 100% solid underfoot!
        if x < 96 || !(-132..132).contains(&y) {
            return Some(if z >= 916 { rows.trim } else { rows.ashlar });
        }
        return None;
    }

    // Open *Grande Galerie* tracery arcade (`z in [652, 896)`):
    if (-132..132).contains(&y) {
        // Central screen (`x in [12, 36)`): slender pointed colonnettes every `28` voxels with open sky behind!
        if !(12 - pad..36 + pad).contains(&x) {
            return None;
        }
        let col_u = (y + 140).rem_euclid(28);
        if col_u < 5 + pad || z < 668 + pad || z >= 872 - pad {
            return Some(rows.trim);
        }
        let su = (col_u - 16).abs();
        if z >= 848 - su * 2 - pad {
            return Some(rows.trim);
        }
        // Delicate trefoil oculus frieze (`z in [852, 872)`).
        return Some(AIR);
    }

    tower_middle_chamber_at(x, y, z, pad, rows)
}

fn tower_middle_chamber_at(x: i32, y: i32, _z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    let (y_lo, y_hi) = if y < 0 {
        (SOUTH_TOWER_Y_LO, -124)
    } else {
        (124, NORTH_TOWER_Y_HI)
    };
    if y < y_lo - pad || y >= y_hi + pad || x >= WEST_MASSIF_END_X - 8 + pad {
        return None;
    }
    let dx_e = (WEST_MASSIF_END_X - 9) - x;
    let dy_s = y - y_lo;
    let dy_n = (y_hi - 1) - y;
    let edge = dx_e.min(dy_s).min(dy_n);
    if edge < 24 + pad {
        return Some(rows.ashlar);
    }
    Some(AIR)
}

/// Evaluates the upper North and South Transept facades (`x in [1,252, 1,580)`, `|y| in [504, 536)`):
/// triforium arcade, the `12.9 m` (`258`-voxel diameter) North and South Rayonnant Rose Windows
/// centered at `(x = 1,416, z = 490)`, pointed rose gable up to `z = 748`, and corner pinnacle turrets.
pub fn transept_rose_facade_at(
    x: i32,
    y: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let ay = y.abs();
    if z < GROUND_STORY_TOP_Z
        || z > 760 + pad
        || !(CROSSING_START_X - 28 - pad..CROSSING_END_X + 28 + pad).contains(&x)
        || !(TRANSEPT_INNER_Y - pad..TRANSEPT_OUTER_Y + 12 + pad).contains(&ay)
    {
        return None;
    }

    // Corner octagonal stair/pinnacle turrets flanking the Transept facades (`z` up to `756`).
    let ux = (x - CROSSING_MID_X).abs();
    if ux >= 136 - pad && ux <= 164 + pad && ay <= TRANSEPT_OUTER_Y + 10 + pad {
        if z < 680 {
            return Some(rows.ashlar);
        }
        let h = z - 680;
        let r = ((14 * (80 + pad - h)) / (80 + pad).max(1)).max(2) + pad;
        if (ux - 148).abs() <= r && (ay - (TRANSEPT_INNER_Y + 14)).abs() <= r {
            return Some(rows.trim);
        }
        return None;
    }

    if !(CROSSING_START_X..CROSSING_END_X).contains(&x) || ay >= TRANSEPT_OUTER_Y + pad {
        return None;
    }

    // Pointed triangular Transept Rose Gable above `z = 668` rising to `z = 748` at `x = 1,416`.
    if z >= VAULT_CROWN_Z + 8 {
        let gable_top = 748 - (ux * 80) / 140 + pad;
        if z > gable_top {
            return None;
        }
        let r2_oc = ux * ux + (z - 700) * (z - 700);
        if pad == 0 && r2_oc < 16 * 16 {
            return Some(AIR);
        }
        return Some(if z >= gable_top - 6 || r2_oc <= 21 * 21 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    // `12.9 m` (`258`-voxel diameter, `r = 129`) North & South Transept Rose Windows!
    let depth = ay - TRANSEPT_INNER_Y;
    let wall_t = TRANSEPT_OUTER_Y - TRANSEPT_INNER_Y;
    let rose_kind = if y >= 0 {
        RoseKind::North
    } else {
        RoseKind::South
    };
    if let Some(m) = rose_tracery_at(
        rose_kind,
        x - CROSSING_MID_X,
        z - ROSE_CENTER_Z,
        depth,
        wall_t,
        pad,
        rows,
    ) {
        return Some(m);
    }

    // Glazed triforium lancet gallery (`z in [264, 344)`) beneath the great Transept Roses!
    if (264..344).contains(&z) && ux < 124 {
        let mid = wall_t / 2;
        let local_u = (x - CROSSING_START_X) % 36;
        let bay_u = (local_u - 18).abs();
        if bay_u >= 3 + pad && z < 336 - bay_u - pad && (depth - mid).abs() > 4 {
            return Some(AIR);
        }
        if bay_u < 4 + pad || z >= 332 {
            return Some(rows.trim);
        }
        if depth == mid || depth == mid + 1 || (pad > 0 && (depth - mid).abs() <= pad) {
            let u_px = (local_u * i32::from(LANCET_GRID_W)) / 36;
            let v_px = ((z - 264) * i32::from(LANCET_GRID_H)) / 76;
            return Some(lancet_glass_at(u_px, v_px, y >= 0, rows));
        }
        return Some(AIR);
    }

    Some(if (350..358).contains(&z) || z >= 656 {
        rows.trim
    } else {
        rows.ashlar
    })
}
