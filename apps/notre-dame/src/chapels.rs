//! All `37` enclosed perimeter and radiating chevet chapels of Notre-Dame de Paris
//! (`14` Nave + `10` Choir + `13` radiating Chevet chapels = `37` chapels, `Plan 0177 Phase 2`).
//!
//! Every chapel is enclosed by its outer perimeter wall, two transverse or radial stone
//! partition walls, paved floor and vaulted ceiling, and opens into the outer aisle or
//! outer ambulatory through a pointed Gothic doorway with unobstructed rectangular clearance
//! exceeding `44` voxels wide (`2.20 m`) by `50` voxels tall (`2.50 m`).

use crate::Rows;
use crate::ashlar::ashlar_skin_at;
use crate::plan::{
    APSE_CX, APSE_CY, CHAPEL_CLEAR_A_HI, CHAPEL_DOOR_CROWN_Z, CHAPEL_DOOR_SPRING_Z,
    CHAPEL_WALL_A_HI, CHOIR_BAY_LEN, CHOIR_END_X, CHOIR_START_X, GROUND_STORY_TOP_Z, NAVE_BAY_LEN,
    NAVE_END_X, NAVE_START_X, OUTER_AISLE_A_HI, OUTER_WALL_A_HI, centerline_y,
};
use svet_world::{AIR, MaterialId};

/// Exact historical count of perimeter and radiating chevet chapels (`14 + 10 + 13 = 37`).
pub const CHAPEL_COUNT: usize = 37;

/// Fixed-point unit vector scale (`16,384 = 1 << 14`) for pure-integer Chevet sector geometry.
pub const Q14: i32 = 16_384;

/// Architectural sector of a chapel in [`chapels`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChapelGroup {
    NaveNorth,
    NaveSouth,
    ChoirNorth,
    ChoirSouth,
    Chevet,
}

/// Geometric descriptor for one of the `37` cathedral chapels, suitable for both CSG rules
/// and automated architectural verification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChapelSpec {
    pub index: usize,
    pub group: ChapelGroup,
    /// Interior test coordinate `[x, y]` near the center of the chapel floor.
    pub center: [i32; 2],
    /// Midpoint `[x, y]` of the chapel doorway inside the threshold arcade wall.
    pub door_center: [i32; 2],
    /// Point `[x, y]` in the outer aisle or outer ambulatory directly outside the doorway.
    pub aisle_point: [i32; 2],
    /// Unit normal `[nx, ny]` in [`Q14`] pointing from `aisle_point` through `door_center` into `center`.
    pub inward_dir_q14: [i32; 2],
}

/// Precomputed `(ray_dir_q14, ccw_normal_q14)` for the `14` radial boundaries dividing the
/// eastern Chevet semicircle (`-90 deg .. +90 deg`) into `13` equal radiating chapels.
const CHEVET_BOUNDARIES: [([i32; 2], [i32; 2]); 14] = [
    ([0, -16384], [16384, 0]),
    ([3921, -15908], [15908, 3921]),
    ([7614, -14507], [14507, 7614]),
    ([10865, -12264], [12264, 10865]),
    ([13484, -9307], [9307, 13484]),
    ([15319, -5810], [5810, 15319]),
    ([16265, -1975], [1975, 16265]),
    ([16265, 1975], [-1975, 16265]),
    ([15319, 5810], [-5810, 15319]),
    ([13484, 9307], [-9307, 13484]),
    ([10865, 12264], [-12264, 10865]),
    ([7614, 14507], [-14507, 7614]),
    ([3921, 15908], [-15908, 3921]),
    ([0, 16384], [-16384, 0]),
];

#[derive(Clone, Copy)]
struct ChevetEntry {
    u_q14: [i32; 2],
    center: [i32; 2],
    door: [i32; 2],
    aisle: [i32; 2],
}

/// Precomputed radial descriptors for the `13` radiating Chevet chapels (`k = 0` south-west
/// ambulatory junction through `k = 6` axial *Chapelle de la Vierge* to `k = 12` north-west
/// ambulatory junction).
const CHEVET_CHAPELS: [ChevetEntry; 13] = [
    ChevetEntry {
        u_q14: [1975, -16265],
        center: [2176, -384],
        door: [2170, -330],
        aisle: [2163, -274],
    },
    ChevetEntry {
        u_q14: [5810, -15319],
        center: [2275, -359],
        door: [2256, -309],
        aisle: [2236, -257],
    },
    ChevetEntry {
        u_q14: [9307, -13484],
        center: [2364, -312],
        door: [2334, -268],
        aisle: [2302, -222],
    },
    ChevetEntry {
        u_q14: [12264, -10865],
        center: [2440, -245],
        door: [2400, -209],
        aisle: [2358, -172],
    },
    ChevetEntry {
        u_q14: [14507, -7614],
        center: [2498, -162],
        door: [2450, -137],
        aisle: [2400, -111],
    },
    ChevetEntry {
        u_q14: [15908, -3921],
        center: [2534, -67],
        door: [2481, -54],
        aisle: [2427, -41],
    },
    ChevetEntry {
        u_q14: [16384, 0],
        center: [2546, 33],
        door: [2492, 33],
        aisle: [2436, 33],
    },
    ChevetEntry {
        u_q14: [15908, 3921],
        center: [2534, 134],
        door: [2481, 121],
        aisle: [2427, 107],
    },
    ChevetEntry {
        u_q14: [14507, 7614],
        center: [2498, 228],
        door: [2450, 203],
        aisle: [2400, 177],
    },
    ChevetEntry {
        u_q14: [12264, 10865],
        center: [2440, 312],
        door: [2400, 276],
        aisle: [2358, 239],
    },
    ChevetEntry {
        u_q14: [9307, 13484],
        center: [2364, 379],
        door: [2334, 334],
        aisle: [2302, 288],
    },
    ChevetEntry {
        u_q14: [5810, 15319],
        center: [2275, 426],
        door: [2256, 375],
        aisle: [2236, 323],
    },
    ChevetEntry {
        u_q14: [1975, 16265],
        center: [2176, 450],
        door: [2170, 397],
        aisle: [2163, 341],
    },
];

/// Returns all `37` [`ChapelSpec`] descriptors in canonical order:
/// `0..7` North Nave, `7..14` South Nave, `14..19` North Choir, `19..24` South Choir,
/// `24..37` Radiating Chevet chapels.
pub fn chapels() -> [ChapelSpec; CHAPEL_COUNT] {
    let mut out = [ChapelSpec {
        index: 0,
        group: ChapelGroup::NaveNorth,
        center: [0, 0],
        door_center: [0, 0],
        aisle_point: [0, 0],
        inward_dir_q14: [0, Q14],
    }; CHAPEL_COUNT];
    let mut idx = 0usize;

    // 7 North Nave chapels + 7 South Nave chapels (`Bays 2..=8`).
    for side in [ChapelGroup::NaveNorth, ChapelGroup::NaveSouth] {
        let sign = if side == ChapelGroup::NaveNorth {
            1
        } else {
            -1
        };
        for b in 0..7 {
            let x_mid = NAVE_START_X + b * NAVE_BAY_LEN + NAVE_BAY_LEN / 2;
            let cy = centerline_y(x_mid);
            let y_off = |half_a: i32| {
                if sign > 0 {
                    cy + (half_a - 1) / 2
                } else {
                    cy - (half_a + 1) / 2
                }
            };
            out[idx] = ChapelSpec {
                index: idx,
                group: side,
                center: [x_mid, y_off(840)],
                door_center: [x_mid, y_off(732)],
                aisle_point: [x_mid, y_off(620)],
                inward_dir_q14: [0, sign * Q14],
            };
            idx += 1;
        }
    }

    // 5 North Choir chapels + 5 South Choir chapels (`Bays 10..=14`, following bent choir axis).
    for side in [ChapelGroup::ChoirNorth, ChapelGroup::ChoirSouth] {
        let sign = if side == ChapelGroup::ChoirNorth {
            1
        } else {
            -1
        };
        for b in 0..5 {
            let x_mid = CHOIR_START_X + b * CHOIR_BAY_LEN + CHOIR_BAY_LEN / 2;
            let cy = centerline_y(x_mid);
            let y_off = |half_a: i32| {
                if sign > 0 {
                    cy + (half_a - 1) / 2
                } else {
                    cy - (half_a + 1) / 2
                }
            };
            out[idx] = ChapelSpec {
                index: idx,
                group: side,
                center: [x_mid, y_off(840)],
                door_center: [x_mid, y_off(732)],
                aisle_point: [x_mid, y_off(620)],
                inward_dir_q14: [0, sign * Q14],
            };
            idx += 1;
        }
    }

    // 13 Radiating Chevet chapels around the semicircular ambulatory (`x >= APSE_CX`).
    for entry in CHEVET_CHAPELS {
        out[idx] = ChapelSpec {
            index: idx,
            group: ChapelGroup::Chevet,
            center: entry.center,
            door_center: entry.door,
            aisle_point: entry.aisle,
            inward_dir_q14: entry.u_q14,
        };
        idx += 1;
    }
    debug_assert_eq!(idx, CHAPEL_COUNT);
    out
}

#[inline]
fn outer_wall_stone(x: i32, y: i32, z: i32, skin_d: i32, pad: i32, rows: &Rows) -> MaterialId {
    if z < 22 {
        rows.plinth
    } else if (22..26).contains(&z) || z >= GROUND_STORY_TOP_Z - 5 {
        rows.trim
    } else if pad == 0 {
        ashlar_skin_at(x, y, z, skin_d, (227..231).contains(&z), rows)
    } else {
        rows.ashlar
    }
}

/// Evaluates Pierre de Montreuil's c. 1270 gabled *Porte Rouge* on the North Choir outer
/// flank (`x in [1,809, 1,873)`, `tdy in [944, 1,004)`, `z in [0, 180)`, `Plan 0222 Phase 2`).
pub fn porte_rouge_at(
    x: i32,
    y: i32,
    tdy: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    const PORTE_ROUGE_X: i32 = 1841;
    let ux = (x - PORTE_ROUGE_X).abs();
    if !(944 - 2 * pad..1004 + 2 * pad).contains(&tdy)
        || !(0..182 + pad).contains(&z)
        || ux > 30 + pad
    {
        return None;
    }
    let gable_z = 178 - (ux * 74) / 30;
    if z > gable_z + pad {
        return None;
    }
    if z >= gable_z - 5 - pad {
        return Some(rows.trim);
    }
    if pad == 0 && z >= gable_z - 7 && tdy >= 976 {
        return Some(rows.soffit_patina);
    }
    let out_d = ((tdy - 960).max(0)) / 2;
    let splay_half = 16 + out_d / 3;
    if ux <= splay_half + 5 + pad {
        let arch_z = 112 + out_d / 3 - (ux * 28) / splay_half.max(1);
        if ux < splay_half - pad && z < arch_z - pad {
            if tdy < 962 + 2 * pad {
                if z < 76 {
                    let on_hinge = pad == 0 && (z == 22 || z == 46 || z == 66 || ux <= 1);
                    return Some(if on_hinge { rows.gilt } else { rows.velvet });
                }
                return Some(rows.trim);
            }
            return Some(if pad > 0 { rows.trim } else { AIR });
        }
        if z < arch_z + 7 + pad {
            return Some(if pad == 0 && out_d % 4 == 3 && z >= 74 {
                rows.soffit_patina
            } else {
                rows.trim
            });
        }
    }
    if tdy >= OUTER_WALL_A_HI - 2 * pad {
        let skin_d = ((1003 - tdy) / 2).min(30 - ux).max(0);
        return Some(outer_wall_stone(x, y, z, skin_d, pad, rows));
    }
    None
}

/// Pointed Gothic doorway intrados height at horizontal offset `u >= 0` from doorway center
/// (`half_w` clear half-width, springing at `CHAPEL_DOOR_SPRING_Z`, pointed apex at `CHAPEL_DOOR_CROWN_Z`).
#[inline]
pub fn pointed_door_z(u: i32, half_w: i32) -> i32 {
    let rise = CHAPEL_DOOR_CROWN_Z - CHAPEL_DOOR_SPRING_Z;
    let t = (u.clamp(0, half_w) * 256) / half_w.max(1);
    CHAPEL_DOOR_CROWN_Z - ((t * (256 + t)) * rise) / (256 * 512)
}

#[inline]
fn wall_stone(z: i32, rows: &Rows) -> MaterialId {
    if z < 22 {
        rows.plinth
    } else if (22..26).contains(&z) || z >= GROUND_STORY_TOP_Z - 5 {
        rows.trim
    } else {
        rows.ashlar
    }
}

/// Evaluates a pierced Gothic wrought-iron & gilt side-chapel grille (`nd-iron` + `nd-gilt`)
/// recessed inside the `a in [728, 736)` central plane of the `20`-voxel chapel arcade wall
/// (`Plan 0223 Phase 2`).
#[inline]
fn chapel_iron_grille_at(
    u: i32,
    wall_a: i32,
    z: i32,
    z_top: i32,
    pad: i32,
    rows: &Rows,
) -> MaterialId {
    if !(728 - 2 * pad..736 + 2 * pad).contains(&wall_a) {
        return AIR;
    }
    if pad > 0 {
        return rows.iron;
    }
    let on_rail = z == 26 || z == 46 || z == 64 || z >= z_top - 2;
    if on_rail {
        return if z >= z_top - 2 && u.rem_euclid(4) == 0 {
            rows.gilt
        } else {
            rows.iron
        };
    }
    if u.rem_euclid(4) == 0 {
        return if z == z_top - 3 || (z == 63 && u.rem_euclid(8) == 0) {
            rows.gilt
        } else {
            rows.iron
        };
    }
    if z >= 66 && (u.rem_euclid(8) - 4).abs() == 2 && z.rem_euclid(6) < 2 {
        return rows.iron;
    }
    AIR
}

/// Evaluates straight Nave (`x in [296, 1,276)`) and Choir (`x in [1,556, 2,126)`) perimeter
/// chapels across `a in [OUTER_AISLE_A_HI - 2*pad, OUTER_WALL_A_HI + 2*pad)`.
pub fn straight_chapel_at(
    x: i32,
    a: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
    open_windows: bool,
) -> Option<MaterialId> {
    let top_z = GROUND_STORY_TOP_Z + pad;
    if z < 0 || z >= top_z || a < OUTER_AISLE_A_HI - 2 * pad || a >= OUTER_WALL_A_HI + 2 * pad {
        return None;
    }
    let (start_x, end_x, bay_len, door_half) = if (NAVE_START_X..NAVE_END_X).contains(&x) {
        (NAVE_START_X, NAVE_END_X, NAVE_BAY_LEN, 32)
    } else if (CHOIR_START_X..CHOIR_END_X).contains(&x) {
        (CHOIR_START_X, CHOIR_END_X, CHOIR_BAY_LEN, 28)
    } else {
        return None;
    };

    let rel = x - start_x;
    let in_bay = rel.rem_euclid(bay_len);
    let dist_part = in_bay.min(bay_len - 1 - in_bay);
    let is_end = x - start_x < 10 + pad || end_x - x <= 10 + pad;

    // Transverse partition walls dividing adjacent chapels (`16` voxels thick, `20` at ends).
    if dist_part < 8 + pad || is_end {
        return Some(wall_stone(z, rows));
    }

    // Outer perimeter wall (`a in [928, 976)`), with high Gothic lancet windows above `z = 112`
    // when `open_windows` is active (Phase 3), keeping `z in 0..112` completely enclosed.
    if a >= CHAPEL_CLEAR_A_HI - 2 * pad {
        if open_windows && pad == 0 && (112..192).contains(&z) {
            let u = (in_bay - bay_len / 2).abs();
            // Twin pointed lancets with central stone mullion (`u < 3`).
            let lu = (u - 15).abs();
            let arch = 192 - ((lu * 20) / 11).max(0);
            if (3..26).contains(&u) && z < arch {
                return Some(AIR);
            }
            if u <= 29 && z < 196 {
                return Some(rows.trim);
            }
        }
        return Some(outer_wall_stone(
            x,
            a / 2,
            z,
            (OUTER_WALL_A_HI - 1 - a) / 2,
            pad,
            rows,
        ));
    }

    // Chapel threshold arcade wall (`a in [712, 752)`): open `45 x 64`-voxel central entrance
    // framed by folded `nd-iron` gate wings, pointed overdoor *imposte* grille (`z >= 64`), and
    // twin flanking Gothic wrought-iron side-lancet screens (`Plan 0223 Phase 2`).
    if a < CHAPEL_WALL_A_HI + 2 * pad {
        let u = (in_bay - bay_len / 2).abs();
        let eff_half = (door_half - pad).max(16);
        if u < eff_half {
            let arch_z = pointed_door_z(u, eff_half) - pad;
            if z < arch_z {
                if u <= 22 - pad && z < 64 - pad {
                    return Some(AIR);
                }
                return Some(chapel_iron_grille_at(u, a, z, arch_z, pad, rows));
            }
            if z < arch_z + 7 {
                return Some(rows.trim);
            }
        } else if u < eff_half + 5 && z < CHAPEL_DOOR_CROWN_Z + 6 {
            return Some(rows.trim);
        } else {
            let side_lo = eff_half + 5;
            let side_hi = bay_len / 2 - 12;
            if (side_lo..side_hi).contains(&u) {
                let side_mid = (side_lo + side_hi) / 2;
                let side_half = ((side_hi - side_lo) / 2).max(4);
                let side_arch = 78 - ((u - side_mid).abs() * 10) / side_half;
                if (26..side_arch - pad).contains(&z) {
                    return Some(chapel_iron_grille_at(u, a, z, side_arch, pad, rows));
                }
                if (23..26).contains(&z) || (side_arch - pad..side_arch + 4).contains(&z) {
                    return Some(rows.trim);
                }
            }
        }
        return Some(wall_stone(z, rows));
    }

    // Vaulted stone chapel ceiling (`z in 204..236 + pad`) closing the top of each chapel room.
    let radial_u = ((a - (CHAPEL_WALL_A_HI + CHAPEL_CLEAR_A_HI) / 2).abs()) / 2;
    let bay_u = (in_bay - bay_len / 2).abs();
    let dome_drop = (radial_u * radial_u) / 180 + (bay_u * bay_u) / 280;
    let vault_intrados = 220 - dome_drop.min(16);
    if z >= vault_intrados - pad {
        if z < vault_intrados + 4 && ((radial_u - bay_u).abs() <= 3 || bay_u <= 2) {
            return Some(rows.trim);
        }
        return Some(if z >= GROUND_STORY_TOP_Z - 4 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    Some(AIR)
}

/// Finds which of the `13` Chevet angular sectors (`0..13`) contains `(dx, dy)` (`dx >= 0`).
#[inline]
pub fn chevet_sector(dx: i32, dy: i32) -> usize {
    let mut lo = 0usize;
    let mut hi = 13usize;
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        let r = CHEVET_BOUNDARIES[mid].0;
        // Cross product `r x p = rx * dy - ry * dx >= 0` means `p` lies at or CCW of boundary `mid`.
        let cross = i64::from(r[0]) * i64::from(dy) - i64::from(r[1]) * i64::from(dx);
        if cross >= 0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Evaluates all `13` radiating Chevet chapels around the eastern semicircular ambulatory
/// (`x >= APSE_CX`, `two_r in [OUTER_AISLE_A_HI - 2*pad, OUTER_WALL_A_HI + 2*pad)`).
pub fn chevet_chapel_at(
    x: i32,
    y: i32,
    two_r: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
    open_windows: bool,
) -> Option<MaterialId> {
    let top_z = GROUND_STORY_TOP_Z + pad;
    if x < APSE_CX
        || z < 0
        || z >= top_z
        || two_r < OUTER_AISLE_A_HI - 2 * pad
        || two_r >= OUTER_WALL_A_HI + 2 * pad
    {
        return None;
    }

    let tdx = 2 * x - 2 * APSE_CX;
    let tdy = 2 * y - (2 * APSE_CY - 1);
    let k = chevet_sector(tdx, tdy);
    let n_lo = CHEVET_BOUNDARIES[k].1;
    let n_hi = CHEVET_BOUNDARIES[k + 1].1;
    // Signed perpendicular distances in half-voxels to sector `k`'s two radial boundary rays.
    let two_d_lo =
        ((i64::from(tdx) * i64::from(n_lo[0]) + i64::from(tdy) * i64::from(n_lo[1])) >> 14) as i32;
    let two_d_hi = (-((i64::from(tdx) * i64::from(n_hi[0]) + i64::from(tdy) * i64::from(n_hi[1]))
        >> 14)) as i32;

    // Constant-thickness `16`-voxel (`two_d < 16`) radial partition walls between adjacent chapels.
    if two_d_lo < 16 + 2 * pad || two_d_hi < 16 + 2 * pad {
        return Some(wall_stone(z, rows));
    }

    let u_dir = CHEVET_CHAPELS[k].u_q14;
    let two_v = ((-i64::from(tdx) * i64::from(u_dir[1]) + i64::from(tdy) * i64::from(u_dir[0]))
        >> 14) as i32;
    let v_abs = two_v.abs() / 2;

    // Curved outer chevet wall (`two_r in [928, 976)`).
    if two_r >= CHAPEL_CLEAR_A_HI - 2 * pad {
        if open_windows && pad == 0 && (112..192).contains(&z) {
            let arch = 192 - ((v_abs * 18) / 22).max(0);
            if (3..24).contains(&v_abs) && z < arch {
                return Some(AIR);
            }
            if v_abs <= 27 && z < 196 {
                return Some(rows.trim);
            }
        }
        return Some(outer_wall_stone(
            x,
            y,
            z,
            (OUTER_WALL_A_HI - 1 - two_r) / 2,
            pad,
            rows,
        ));
    }

    // Radiating chapel threshold arcade ring (`two_r in [712, 752)`): open `45 x 64`-voxel
    // entrance framed by wrought-iron gate wings and pointed overdoor tympanum grille.
    if two_r < CHAPEL_WALL_A_HI + 2 * pad {
        let eff_half = (26 - pad).max(14);
        if v_abs <= eff_half {
            let arch_z = pointed_door_z(v_abs, eff_half) - pad;
            if z < arch_z {
                if v_abs <= 22 - pad && z < 64 - pad {
                    return Some(AIR);
                }
                return Some(chapel_iron_grille_at(v_abs, two_r, z, arch_z, pad, rows));
            }
            if z < arch_z + 7 {
                return Some(rows.trim);
            }
        } else if v_abs <= eff_half + 4 && z < CHAPEL_DOOR_CROWN_Z + 6 {
            return Some(rows.trim);
        }
        return Some(wall_stone(z, rows));
    }

    // Vaulted ceiling closing each radiating chevet chapel (`z in 206..236 + pad`).
    let radial_u = ((two_r - (CHAPEL_WALL_A_HI + CHAPEL_CLEAR_A_HI) / 2).abs()) / 2;
    let dome_drop = (radial_u * radial_u) / 180 + (v_abs * v_abs) / 180;
    let vault_intrados = 220 - dome_drop.min(14);
    if z >= vault_intrados - pad {
        if z < vault_intrados + 4 && (radial_u - v_abs).abs() <= 3 {
            return Some(rows.trim);
        }
        return Some(if z >= GROUND_STORY_TOP_Z - 4 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    Some(AIR)
}
