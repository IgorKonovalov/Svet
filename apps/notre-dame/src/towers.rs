//! North Tower helical stone staircase, `69.0 m` (`z = 1,380`) unequal North and South
//! Bell-Chamber Towers, `4`-order `36`-voxel stepped *abat-sons* louver splays, vertical
//! beaded/crocketed buttress shaft bundles, corbel-table cornices, projecting corner
//! gargoyles, pierced quatrefoil crown balustrades, and `71.1 m` (`z = 1,422`) capped
//! octagonal corner *tourelles* (`Plan 0177 Phase 3`, `Plan 0222 Phase 1`).

use crate::Rows;
use crate::ashlar::ashlar_skin_at;
use crate::fleche::oct_dist;
use crate::plan::{
    CHIMERA_GALLERY_Z, TOURELLE_TOP_Z, TOWER_TOP_Z, WEST_MASSIF_END_X, WEST_OUTER_X,
};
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

/// Depth in `5 cm` voxels across the `4` concentric stepped colonnette archivolt orders of
/// each belfry louver opening (`1.80 m` = `36` voxels, backed by `8` voxels of *abat-sons*).
pub const BELFRY_SPLAY_DEPTH: i32 = 36;
const BELFRY_WALL_T: i32 = 44;

/// Top elevation of the stepped foliate stone pedestals carrying the *Galerie des Chimeres* statues.
pub const CHIMERA_PEDESTAL_TOP_Z: i32 = CHIMERA_GALLERY_Z + 34;
/// Western balustrade `y` stations of the `12` *Galerie des Chimeres* pedestals.
pub const CHIMERA_WEST_YS: [i32; 12] =
    [-320, -240, -160, -104, -52, 0, 52, 104, 160, 240, 310, 360];
/// North Tower inner-east gallery corner `y` stations for *Le Stryge* (`106`) and winged chimera (`125`).
pub const CHIMERA_EAST_OVERLOOK_YS: [i32; 2] = [106, 125];

/// Evaluates the projecting stepped moulded stone pedestals with carved foliate friezes
/// (`z in [936, 954)`) supporting the *Galerie des Chimeres* statues (`Plan 0222 Phase 2`).
#[inline]
pub fn chimera_pedestal_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if !(936..CHIMERA_PEDESTAL_TOP_Z + pad).contains(&z) {
        return None;
    }
    let step = ((z - 936).clamp(0, 16)) / 2; // corbel flares outward by 0..=8 voxels
    for py in CHIMERA_WEST_YS {
        if (y - py).abs() <= 9 + pad && (4 - step - pad..18 + pad).contains(&x) {
            if pad == 0 && (942..949).contains(&z) && x <= 6 - step / 2 && ((x + y + z) & 3 == 0) {
                return Some(rows.soffit_patina);
            }
            return Some(rows.trim);
        }
    }
    for py in CHIMERA_EAST_OVERLOOK_YS {
        if y < 132 + pad && (y - py).abs() <= 8 + pad && (82 - pad..97 + step + pad).contains(&x) {
            if pad == 0 && (942..949).contains(&z) && x >= 94 + step / 2 && ((x + y + z) & 3 == 0) {
                return Some(rows.soffit_patina);
            }
            return Some(rows.trim);
        }
    }
    None
}

/// Pierced Gothic quatrefoil / diagonal-cross (`XXXX`) balustrade aperture test inside a
/// `16 x 16` voxel bay `(along, dz in 0..16)`.
#[inline]
pub const fn quatrefoil_balustrade_air(along: i32, dz: i32) -> bool {
    let u = along.rem_euclid(16);
    if u < 2 || u >= 14 || dz < 1 || dz >= 15 {
        return false;
    }
    if (u - 7).abs() <= 1 && (dz - 7).abs() <= 1 {
        return true;
    }
    if (u - dz).abs() <= 1 || (u + dz - 15).abs() <= 1 {
        return false;
    }
    let du = (u - 7).abs();
    let dv = (dz - 7).abs();
    !(du <= 3 && dv <= 3 && du + dv == 3)
}

/// Evaluates the walkable North Tower helical stone staircase (`x in [84, 220)`, `y in [264, 400)`,
/// `z in [0, 1,012)`).
pub fn north_tower_stair_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if !(STAIR_X_LO..STAIR_X_HI).contains(&x)
        || !(STAIR_Y_LO..STAIR_Y_HI).contains(&y)
        || !(0..STAIR_TOP_Z + pad).contains(&z)
    {
        return None;
    }
    if pad > 0 {
        return Some(rows.ashlar);
    }
    if z >= 996 {
        return Some(if z >= 1008 { rows.trim } else { rows.ashlar });
    }
    if (264..276).contains(&y) && (100..132).contains(&x) && (0..72).contains(&z) {
        return Some(AIR);
    }
    if (84..96).contains(&x) && (352..384).contains(&y) && (CHIMERA_GALLERY_Z..988).contains(&z) {
        return Some(AIR);
    }
    if y >= 388 && (146..158).contains(&x) && (56..84).contains(&z.rem_euclid(STAIR_TURN_Z)) {
        return Some(AIR);
    }
    if !(96..208).contains(&x) || !(276..388).contains(&y) {
        return Some(if z < 24 { rows.plinth } else { rows.ashlar });
    }
    if (136..168).contains(&x) && (316..348).contains(&y) {
        return Some(if z % 24 < 3 { rows.trim } else { rows.ashlar });
    }

    let (seg, offset) = stair_ring_segment(x, y);
    let k_guess = ((z + 12).div_euclid(STAIR_TURN_Z)).clamp(0, 9);
    for k in [k_guess - 1, k_guess, k_guess + 1] {
        if !(0..=9).contains(&k) || (k == 9 && seg == 7) {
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
        if tread_z > 0 && (tread_z - 12..tread_z).contains(&z) {
            return Some(if z >= tread_z - 2 {
                rows.trim
            } else {
                rows.ashlar
            });
        }
    }
    Some(AIR)
}

#[inline]
fn stair_ring_segment(x: i32, y: i32) -> (i32, i32) {
    if y < 316 {
        if x < 136 {
            (0, 0)
        } else if x < 168 {
            (1, ((x - 136) / 4 + 1) * 3)
        } else {
            (2, 24)
        }
    } else if y < 348 {
        if x >= 168 {
            (3, 24 + ((y - 316) / 4 + 1) * 3)
        } else {
            (7, 72 + ((347 - y) / 4 + 1) * 3)
        }
    } else if x >= 168 {
        (4, 48)
    } else if x >= 136 {
        (5, 48 + ((167 - x) / 4 + 1) * 3)
    } else {
        (6, 72)
    }
}

/// Evaluates a twin pointed Gothic belfry louver opening (`z in [964, 1304)`) with `4`
/// concentric stepped colonnette archivolt orders spanning [`BELFRY_SPLAY_DEPTH`] (`36` voxels)
/// ahead of recessed inclined `rows.slate` *abat-sons* louvers (`depth in 36..44`).
#[inline]
fn belfry_opening_at(
    u_face: i32,
    half_face: i32,
    depth: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if !(964..1304).contains(&z) || depth < -pad || depth >= BELFRY_WALL_T + pad {
        return None;
    }
    let lancet_gap = half_face / 2;
    let lancet_half = (half_face / 2 - 10).max(20);
    let lu = (u_face.abs() - lancet_gap).abs();
    if lu > lancet_half + 6 + pad {
        return None;
    }
    let t = (lu.clamp(0, lancet_half) * 256) / lancet_half;
    let arch_z = 1296 - ((t * (256 + t)) * 60) / (256 * 512);
    if z >= arch_z + 6 + pad {
        return None;
    }
    if lu >= lancet_half - pad || z >= arch_z - pad || z < 970 + pad {
        return Some(rows.trim);
    }
    if pad > 0 {
        if (2..=8).contains(&pad) && depth < pad {
            return Some(AIR);
        }
        return Some(rows.slate);
    }

    if depth < BELFRY_SPLAY_DEPTH {
        let order = depth / 9;
        let in_ord = depth % 9;
        let ord_clear_half = (lancet_half - 3 - order * 4).max(6);
        let ord_arch_z = arch_z - 3 - order * 5;
        let ord_sill_z = 970 + order * 2;
        if lu < ord_clear_half && (ord_sill_z..ord_arch_z).contains(&z) {
            return Some(AIR);
        }
        let in_groove = in_ord >= 7 || (ord_arch_z..ord_arch_z + 2).contains(&z);
        return Some(if in_groove {
            rows.soffit_patina
        } else {
            rows.trim
        });
    }

    let inner_clear = (lancet_half - 16).max(6);
    if lu >= inner_clear || lu <= 2 || z >= arch_z - 19 || z < 978 {
        return Some(rows.slate);
    }
    if (z + depth).rem_euclid(12) >= 6 {
        return Some(AIR);
    }
    Some(rows.slate)
}

/// Evaluates the octagonal corner stair-turret cap (*tourelle*, `z in [1,352, 1,422]`).
#[inline]
fn corner_tourelle_at(
    x: i32,
    y: i32,
    y_lo: i32,
    y_hi: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if !(1352..=TOURELLE_TOP_Z + pad).contains(&z) {
        return None;
    }
    let cx = 28;
    let cy = if y_lo > 0 { y_hi - 26 } else { y_lo + 26 };
    let ax = (x - cx).abs();
    let ay = (y - cy).abs();
    let od = oct_dist(ax, ay);
    if od > 14 + pad {
        return None;
    }
    if z < 1390 {
        if od > 13 + pad {
            return None;
        }
        if pad == 0 {
            if z >= 1384 {
                return Some(rows.trim);
            }
            if od <= 2 {
                return Some(rows.trim);
            }
            if (1362..1382).contains(&z) && (ax <= 1 || ay <= 1) && od >= 9 {
                return Some(AIR);
            }
            if od < 9 {
                return Some(AIR);
            }
            return Some(ashlar_skin_at(x, y, z, 13 - od, z == 1383, rows));
        }
        return Some(if z >= 1384 { rows.trim } else { rows.ashlar });
    }
    if z < 1418 {
        let h = z - 1390;
        let r = ((12 * (28 - h)) / 28).max(2) + pad;
        let on_rib = ax <= 2 || ay <= 2 || (ax - ay).abs() <= 2;
        let crocket = if pad == 0 && h % 7 < 2 && on_rib {
            2
        } else {
            0
        };
        return (od <= r + crocket).then_some(rows.trim);
    }
    (od <= 2 + pad).then_some(rows.trim)
}

#[inline]
fn tower_corner_gargoyle_at(
    [x, y, z]: [i32; 3],
    x_hi: i32,
    (y_lo, y_hi): (i32, i32),
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if !(1334..1344).contains(&z) {
        return None;
    }
    let on_w = (-18 - pad..WEST_OUTER_X).contains(&x)
        && ((y - (y_lo + 16)).abs() <= 2 + pad || (y - (y_hi - 16)).abs() <= 2 + pad);
    let on_s = y_lo < 0
        && (y_lo - 18 - pad..y_lo).contains(&y)
        && ((x - 16).abs() <= 2 + pad || (x - (x_hi - 16)).abs() <= 2 + pad);
    let on_n = y_lo > 0
        && (y_hi..y_hi + 18 + pad).contains(&y)
        && ((x - 16).abs() <= 2 + pad || (x - (x_hi - 16)).abs() <= 2 + pad);
    if !(on_w || on_s || on_n) || (pad == 0 && z >= 1341) {
        return None;
    }
    Some(if pad == 0 && z == 1334 {
        rows.soffit_patina
    } else {
        rows.trim
    })
}

#[inline]
fn tower_west_buttress_bundle_at(
    x: i32,
    y: i32,
    y_lo: i32,
    y_hi: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if x < WEST_OUTER_X - 10 - pad || !(y_lo - pad..y_hi + pad).contains(&y) || z >= 1336 {
        return None;
    }
    let in_s = y < y_lo + 36 + pad;
    let in_n = y >= y_hi - 36 - pad;
    if !in_s && !in_n {
        return None;
    }
    if z >= 1292 {
        let local_u = if in_s {
            (y - (y_lo + 18)).abs()
        } else {
            (y - (y_hi - 18)).abs()
        };
        return (z <= 1332 - local_u * 2 + pad).then_some(rows.trim);
    }
    if pad == 0 {
        let local_y = if in_s { y - y_lo } else { (y_hi - 1) - y };
        let shaft_mod = local_y.rem_euclid(11);
        if (3..=7).contains(&shaft_mod) && x <= -7 {
            return Some(rows.trim);
        }
        if x == -10 && !(3..=7).contains(&shaft_mod) && z % 6 >= 2 {
            return None;
        }
        if x == -8 && (shaft_mod == 2 || shaft_mod == 8) {
            return Some(rows.soffit_patina);
        }
        return Some(ashlar_skin_at(x, y, z, (x + 10).max(0), false, rows));
    }
    Some(rows.ashlar)
}

/// Evaluates one of the two unequal `69.0 m` (`z = 1,380`) Bell-Chamber Towers + `71.1 m`
/// (`z = 1,422`) corner *tourelles* above the `46.0 m` (`z = 920`) Chimera Gallery.
pub fn upper_bell_tower_at(
    x: i32,
    y: i32,
    y_lo: i32,
    y_hi: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let x_hi = WEST_MASSIF_END_X - 8;
    if !(WEST_OUTER_X - 20 - pad..x_hi + pad).contains(&x)
        || !(y_lo - 20 - pad..y_hi + 20 + pad).contains(&y)
        || !(CHIMERA_GALLERY_Z..=TOURELLE_TOP_Z + pad).contains(&z)
    {
        return None;
    }
    if let Some(m) = corner_tourelle_at(x, y, y_lo, y_hi, z, pad, rows) {
        return Some(m);
    }
    if z > TOWER_TOP_Z + pad {
        return None;
    }
    if let Some(m) = chimera_pedestal_at(x, y, z, pad, rows) {
        return Some(m);
    }
    if let Some(m) = tower_corner_gargoyle_at([x, y, z], x_hi, (y_lo, y_hi), pad, rows) {
        return Some(m);
    }
    if x < WEST_OUTER_X {
        return tower_west_buttress_bundle_at(x, y, y_lo, y_hi, z, pad, rows);
    }
    if !(y_lo - pad..y_hi + pad).contains(&y) {
        return None;
    }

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
    if pad == 0 && (0..24).contains(&x) && (y_lo + 24..y_hi - 24).contains(&y) && z < 956 {
        if z < 948 && (4..18).contains(&x) {
            if (926..942).contains(&z)
                && (6..16).contains(&x)
                && quatrefoil_balustrade_air(y, z - 926)
            {
                return Some(AIR);
            }
            return Some(rows.trim);
        }
        return Some(AIR);
    }

    let dx_we = (x - WEST_OUTER_X).min((x_hi - 1) - x);
    let dy_sn = (y - y_lo).min((y_hi - 1) - y);
    let edge_d = dx_we.min(dy_sn);
    let along = if dx_we < dy_sn { y } else { x };

    if z >= 1352 {
        if edge_d < 14 + pad {
            if pad == 0
                && (1358..1374).contains(&z)
                && (3..=11).contains(&edge_d)
                && quatrefoil_balustrade_air(along, z - 1358)
            {
                return Some(AIR);
            }
            return Some(rows.trim);
        }
        return Some(AIR);
    }
    if z >= 1324 {
        if z >= 1336 {
            return Some(if edge_d < 14 { rows.trim } else { rows.plinth });
        }
        if edge_d < 10 {
            return Some(if z >= 1332 || pad > 0 || along.rem_euclid(10) < 5 {
                rows.trim
            } else {
                rows.soffit_patina
            });
        }
        return Some(rows.ashlar);
    }
    if edge_d >= BELFRY_WALL_T + pad {
        return Some(AIR);
    }

    let y_mid = (y_lo + y_hi) / 2;
    let half_y = (y_hi - y_lo) / 2;
    if dx_we < BELFRY_WALL_T + pad
        && dy_sn >= 24
        && let Some(m) = belfry_opening_at(y - y_mid, half_y - 20, dx_we, z, pad, rows)
    {
        return Some(m);
    }
    if dy_sn < BELFRY_WALL_T + pad
        && dx_we >= 24
        && let Some(m) = belfry_opening_at(x - x_hi / 2, x_hi / 2 - 20, dy_sn, z, pad, rows)
    {
        return Some(m);
    }

    if (956..964).contains(&z)
        || (1314..1324).contains(&z)
        || (dx_we < 32 && dy_sn < 32 && edge_d < 6)
    {
        if pad == 0
            && z == 963
            && x < 16
            && (3..=4).contains(&dx_we)
            && dy_sn >= 24
            && y.rem_euclid(28) < 2
        {
            return Some(rows.facade_flood);
        }
        return Some(rows.trim);
    }
    if pad == 0 {
        let sheltered = (953..956).contains(&z) || (1310..1314).contains(&z);
        return Some(ashlar_skin_at(x, y, z, edge_d, sheltered, rows));
    }
    Some(rows.ashlar)
}
