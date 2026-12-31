//! West Facade upper stories (trefoil-canopied *Galerie des Rois*, historical `9.60 m`
//! West Rose story behind the *Balustrade of the Virgin* and overarching tower blind-arches,
//! unbroken *Grande Galerie* central + twin tower double-lancet trefoil colonnades, and
//! continuous pierced quatrefoil *Galerie des Chimeres* balustrade) and `13.10 m` North/South
//! Transept Rose gables (`Plan 0177 Phase 3`, `Plan 0222 Phase 1`).

pub use crate::towers::{
    BELFRY_SPLAY_DEPTH, CHIMERA_EAST_OVERLOOK_YS, CHIMERA_PEDESTAL_TOP_Z, CHIMERA_WEST_YS,
    STAIR_TOP_Z, STAIR_TURN_Z, STAIR_X_HI, STAIR_X_LO, STAIR_Y_HI, STAIR_Y_LO, chimera_pedestal_at,
    north_tower_stair_at, quatrefoil_balustrade_air, upper_bell_tower_at,
};

use crate::Rows;
use crate::ashlar::ashlar_skin_at;
use crate::bays::virgin_portal_gable_at;
use crate::glass::{LANCET_GRID_H, LANCET_GRID_W, RoseKind, lancet_glass_at, rose_glass_at};
use crate::plan::{
    CHIMERA_GALLERY_Z, CROSSING_END_X, CROSSING_MID_X, CROSSING_START_X, GROUND_STORY_TOP_Z,
    NORTH_TOWER_Y_HI, NORTH_TOWER_Y_LO, SOUTH_TOWER_Y_HI, SOUTH_TOWER_Y_LO, TOURELLE_TOP_Z,
    TOWER_TOP_Z, TRANSEPT_INNER_Y, TRANSEPT_OUTER_Y, VAULT_CROWN_Z, WEST_INNER_X,
    WEST_MASSIF_END_X, WEST_OUTER_X,
};
use crate::roof::quatrefoil_oculus_at;
use crate::tracery::{ROSE_CENTER_Z, rose_tracery_at};
use svet_world::{AIR, MaterialId};

/// Top elevation of the standing stone statues crowning the North and South Transept gables (`39.30 m`).
pub const TRANSEPT_GABLE_STATUE_TOP_Z: i32 = 786;

/// Recessed carved circular trefoil spandrel medallion of radius `r` at local `(du, dv)`.
#[inline]
fn trefoil_medallion_at(
    du: i32,
    dv: i32,
    r: i32,
    depth: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if depth >= 6 + pad {
        return None;
    }
    let r2 = du * du + dv * dv;
    let r_out = r + pad;
    if r2 > r_out * r_out {
        return None;
    }
    let r_in = (r - 4 - pad).max(4);
    if r2 >= r_in * r_in {
        return Some(rows.trim);
    }
    if pad > 0 {
        return Some(rows.ashlar);
    }
    if depth < 3 {
        return Some(AIR);
    }
    let cusp_top = du.abs() <= 2 && dv >= r_in / 2;
    let cusp_side = dv <= -1 && (du.abs() - r_in / 2).abs() <= 2;
    Some(if cusp_top || cusp_side {
        rows.trim
    } else {
        rows.soffit_patina
    })
}

/// Evaluates the Rose-story flanking tower blind-arch (`z in [368, 636)`): `26`-voxel-deep
/// overarching pointed arch enclosing twin glazed lancets and a circular tympanum oculus.
fn tower_rose_blind_arch_at(
    x: i32,
    y: i32,
    z: i32,
    tu_signed: i32,
    arch_half: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let tu = tu_signed.abs();
    if !(368..636).contains(&z) || tu > arch_half + 8 + pad {
        return None;
    }
    let spring_z = 516;
    let crown_z = 628;
    let t = (tu.clamp(0, arch_half) * 256) / arch_half;
    let outer_arch_z = crown_z - ((t * (256 + t)) * (crown_z - spring_z)) / (256 * 512);
    if z >= outer_arch_z + 8 + pad {
        return None;
    }
    if tu >= arch_half - pad || z >= outer_arch_z - pad {
        if x < 18 + pad {
            return Some(if pad == 0 && x >= 12 && z >= spring_z {
                rows.soffit_patina
            } else {
                rows.trim
            });
        }
        return None;
    }
    if x < 14 - pad {
        let ord_step = (x / 5) * 3;
        if tu >= arch_half - 3 - ord_step || z >= outer_arch_z - 3 - ord_step {
            return Some(if pad == 0 && x % 5 == 4 {
                rows.soffit_patina
            } else {
                rows.trim
            });
        }
        if z < 372 + pad {
            if pad == 0 && z == 371 && (5..=6).contains(&x) && y.rem_euclid(28) < 2 {
                return Some(rows.facade_flood);
            }
            return Some(rows.trim);
        }
        return Some(if pad > 0 { rows.ashlar } else { AIR });
    }

    let dz_oc = z - 574;
    let r2_oc = tu_signed * tu_signed + dz_oc * dz_oc;
    if r2_oc <= (25 + pad) * (25 + pad) {
        if r2_oc >= (19 - pad) * (19 - pad) {
            return Some(rows.trim);
        }
        if x < 26 - pad {
            return Some(if pad > 0 { rows.trim } else { AIR });
        }
        let on_glass = x == 28 || x == 29 || (pad > 0 && (x - 28).abs() <= pad);
        if on_glass {
            return Some(rose_glass_at(
                RoseKind::West,
                tu_signed * 4,
                dz_oc * 4,
                rows,
            ));
        }
        return Some(if pad > 0 { rows.ashlar } else { AIR });
    }

    let lancet_mid = arch_half / 2;
    let lancet_half = (arch_half / 2 - 8).max(16);
    let lu_signed = tu - lancet_mid;
    let lu = lu_signed.abs();
    if (372..548).contains(&z) && tu >= 6 && lu <= lancet_half + 4 + pad {
        let lt = (lu.clamp(0, lancet_half) * 256) / lancet_half;
        let l_arch = 542 - ((lt * (256 + lt)) * 32) / (256 * 512);
        if z < l_arch + 4 + pad {
            if lu >= lancet_half - pad || z >= l_arch - pad || z < 376 + pad {
                return Some(rows.trim);
            }
            if x < 26 - pad {
                return Some(if pad > 0 { rows.trim } else { AIR });
            }
            let on_glass = x == 28 || x == 29 || (pad > 0 && (x - 28).abs() <= pad);
            if on_glass {
                let u_px = ((lu_signed + lancet_half) * i32::from(LANCET_GRID_W))
                    / (2 * lancet_half).max(1);
                let v_px = ((z - 376) * i32::from(LANCET_GRID_H)) / 166;
                return Some(lancet_glass_at(u_px, v_px, false, rows));
            }
            return Some(if pad > 0 { rows.ashlar } else { AIR });
        }
    }

    if x < 26 - pad {
        if tu <= 4 + pad && z < 548 {
            return Some(rows.trim);
        }
        return Some(if pad > 0 { rows.ashlar } else { AIR });
    }
    Some(if pad == 0 {
        ashlar_skin_at(x, y, z, x - 26, z >= outer_arch_z - 10, rows)
    } else {
        rows.ashlar
    })
}

/// Evaluates the Rose story (`z in [336, 652)`): pierced *Balustrade of the Virgin*,
/// Virgin/Angels figures, spandrel trefoil medallions, and overarching tower blind-arches.
fn west_rose_story_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if x >= WEST_INNER_X {
        if (-128..128).contains(&y) {
            return None;
        }
        return tower_middle_chamber_at(x, y, z, pad, rows);
    }

    if z < 364 {
        if pad == 0
            && z == 339
            && (-124..124).contains(&y)
            && (8..=9).contains(&x)
            && y.rem_euclid(28) < 2
        {
            return Some(rows.facade_flood);
        }
        if !(340..359).contains(&z) {
            if x < 8 + pad || x >= 16 - pad {
                return Some(rows.trim);
            }
            return Some(if pad > 0 { rows.trim } else { AIR });
        }
        if x < 7 + pad {
            if pad == 0 && (2..6).contains(&x) && y.rem_euclid(10) >= 4 {
                return Some(AIR);
            }
            return Some(rows.trim);
        }
        if x < 16 - pad {
            return Some(if pad > 0 { rows.ashlar } else { AIR });
        }
        return Some(if pad == 0 {
            ashlar_skin_at(x, y, z, x - 16, z >= 356, rows)
        } else {
            rows.ashlar
        });
    }

    if pad == 0 && (2..10).contains(&x) && (364..404).contains(&z) {
        let on_virgin = y.abs() <= 4;
        let on_angel = (y.abs() - 34).abs() <= 3 && z < 394;
        if on_virgin || on_angel {
            return Some(rows.trim);
        }
    }

    if (-132..132).contains(&y) {
        if let Some(m) = trefoil_medallion_at(y.abs() - 96, z - 602, 17, x, pad, rows) {
            return Some(m);
        }
        if z >= 644 {
            return Some(rows.trim);
        }
        return Some(if pad == 0 {
            ashlar_skin_at(x, y, z, x, (640..644).contains(&z), rows)
        } else {
            rows.ashlar
        });
    }

    let (tower_mid, arch_half) = if y < 0 { (-252, 78) } else { (266, 86) };
    let tu_signed = y - tower_mid;
    if let Some(m) = trefoil_medallion_at(
        tu_signed.abs() - (arch_half - 10),
        z - 612,
        14,
        x,
        pad,
        rows,
    ) {
        return Some(m);
    }
    if let Some(m) = tower_rose_blind_arch_at(x, y, z, tu_signed, arch_half, pad, rows) {
        return Some(m);
    }

    if z >= 644 {
        return Some(rows.trim);
    }
    Some(if pad == 0 {
        let skin_d = x.min(y - SOUTH_TOWER_Y_LO).min(NORTH_TOWER_Y_HI - 1 - y);
        ashlar_skin_at(x, y, z, skin_d, (640..644).contains(&z), rows)
    } else {
        rows.ashlar
    })
}

/// Evaluates one twin double-lancet trefoil-cusped open colonnade bay of the *Grande Galerie*
/// (`z in [652, 896)`) across `[bay_lo, bay_hi)` (`[-340, -148)` on South, `[148, 372)` on North).
fn tower_grande_galerie_bay_at(
    x: i32,
    y: i32,
    bay_lo: i32,
    bay_hi: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if x >= 82 + pad {
        return tower_middle_chamber_at(x, y, z, pad, rows);
    }
    if z < 668 + pad {
        if pad == 0 && z == 667 && (3..=4).contains(&x) && y.rem_euclid(28) < 2 {
            return Some(rows.facade_flood);
        }
        return Some(if z >= 662 || x < 8 {
            rows.trim
        } else {
            rows.ashlar
        });
    }
    if z >= 876 - pad {
        if pad == 0 && (876..884).contains(&z) && x < 10 && y.rem_euclid(10) >= 5 {
            return Some(rows.soffit_patina);
        }
        return Some(if x < 14 || z >= 888 {
            rows.trim
        } else {
            rows.ashlar
        });
    }

    let bw = (bay_hi - bay_lo) / 2;
    let b0 = if y >= bay_lo + bw {
        bay_lo + bw
    } else {
        bay_lo
    };
    let u = y - b0;
    let cu = y - (b0 + bw / 2);

    if x >= 54 - pad {
        let sub_u = (cu.abs() - bw / 4).abs();
        if pad == 0 && x < 58 && (710..788).contains(&z) && sub_u <= 4 {
            return Some(rows.slate);
        }
        return Some(if pad == 0 {
            ashlar_skin_at(x, y, z, x - 54, z >= 856, rows)
        } else {
            rows.ashlar
        });
    }
    if x >= 22 + pad {
        if z >= 866 - pad {
            return Some(if pad == 0 {
                rows.soffit_patina
            } else {
                rows.ashlar
            });
        }
        if (u < 5 + pad || u >= bw - 5 - pad) && z >= 832 - pad {
            return Some(rows.trim);
        }
        return Some(if pad > 0 && x >= 46 { rows.ashlar } else { AIR });
    }
    if x < 6 - pad {
        let outer_arch = 874 - (cu.abs() * 44) / (bw / 2).max(1);
        if x >= 3 && (outer_arch - 4..=outer_arch + 4).contains(&z) {
            return Some(rows.trim);
        }
        return Some(AIR);
    }

    if u < 7 + pad || u >= bw - 7 - pad {
        return Some(rows.trim);
    }
    if z < 816 {
        let cap_half = if z >= 804 { 5 + pad } else { 3 + pad };
        if cu.abs() <= cap_half {
            return Some(if pad == 0 && (802..805).contains(&z) {
                rows.soffit_patina
            } else {
                rows.trim
            });
        }
    }

    let inner_c = 4;
    let outer_c = bw / 2 - 7;
    let sub_mid = (inner_c + outer_c) / 2;
    let sub_half = ((outer_c - inner_c) / 2 + 1).max(10);
    let su = (cu.abs() - sub_mid).abs();
    if z < 842 {
        let sub_arch_z = 840 - (su * 34) / sub_half;
        if su < sub_half - pad && z < sub_arch_z - pad {
            if pad == 0 && (808..822).contains(&z) && su >= sub_half - 5 {
                return Some(if z < 812 {
                    rows.soffit_patina
                } else {
                    rows.trim
                });
            }
            return Some(AIR);
        }
        return Some(
            if pad == 0 && z >= sub_arch_z - 2 && (10..18).contains(&x) {
                rows.soffit_patina
            } else {
                rows.trim
            },
        );
    }

    let dz_oc = z - 856;
    let r2_oc = cu * cu + dz_oc * dz_oc;
    if pad == 0 && r2_oc < 9 * 9 {
        let cusp = (cu.abs() <= 2 && dz_oc <= -5) || (dz_oc >= 3 && (cu.abs() - 5).abs() <= 1);
        return Some(if cusp { rows.trim } else { AIR });
    }
    if r2_oc <= (13 + pad) * (13 + pad) {
        return Some(rows.trim);
    }
    let outer_arch = 874 - (cu.abs() * 32) / (bw / 2).max(1);
    if pad == 0 && z > outer_arch + 4 && (10..18).contains(&x) {
        return Some(rows.soffit_patina);
    }
    Some(rows.trim)
}

#[inline]
fn west_upper_buttresses_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if x < -12 - pad {
        return None;
    }
    let buttresses = [(-384, -340), (-156, -132), (132, 158), (372, 416)];
    for (blo, bhi) in buttresses {
        if (blo - pad..bhi + pad).contains(&y) {
            let b_mid = (blo + bhi) / 2;
            let bu = (y - b_mid).abs();
            // Projecting `x = -10..-9` buttress-cheek & top-cap `2200 K` Parisian floodlight
            // pucks (`pad == 0`) sitting strictly in front of the `x = 0` West Facade plane so
            // grazing upward/lateral rays illuminate portals, West Rose, Grande Galerie & towers.
            if pad == 0 && (-10..=-9).contains(&x) {
                if z == 915 && bu <= 1 {
                    return Some(rows.facade_flood);
                }
                let on_bay_cheek = (y == blo && blo > -384) || (y == bhi - 1 && bhi < 416);
                if on_bay_cheek
                    && ((260..=261).contains(&z)
                        || (440..=441).contains(&z)
                        || (680..=681).contains(&z))
                {
                    return Some(rows.facade_flood);
                }
            }
            if (332..342).contains(&z) || (646..656).contains(&z) || z >= 910 {
                return Some(rows.trim);
            }
            if pad == 0
                && blo.abs() < 200
                && (368..418).contains(&z)
                && (-11..-4).contains(&x)
                && bu <= 3
            {
                return Some(if z >= 408 {
                    rows.soffit_patina
                } else {
                    rows.trim
                });
            }
            if (840..884).contains(&z) && x < -8 && bu <= 10 && z <= 882 - bu * 3 {
                return Some(rows.trim);
            }
            if pad == 0 {
                let skin_d = (x + 12).min(y - blo).min(bhi - 1 - y);
                let sheltered =
                    (328..332).contains(&z) || (642..646).contains(&z) || (906..910).contains(&z);
                return Some(ashlar_skin_at(x, y, z, skin_d, sheltered, rows));
            }
            return Some(rows.ashlar);
        }
    }
    None
}

#[inline]
fn galerie_des_rois_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if x >= WEST_INNER_X {
        if (SOUTH_TOWER_Y_HI..NORTH_TOWER_Y_LO).contains(&y) {
            return None;
        }
        return tower_middle_chamber_at(x, y, z, pad, rows);
    }
    if z >= 328 {
        return Some(rows.trim);
    }
    let niche = (y - SOUTH_TOWER_Y_LO).rem_euclid(28);
    let nu = (niche - 14).abs();
    if pad == 0 && z == 241 && (3..=4).contains(&x) && (13..=14).contains(&niche) {
        return Some(rows.facade_flood);
    }
    if x < 12 && (242..326).contains(&z) {
        if !(3..25).contains(&niche) {
            return Some(if pad == 0 && (298..301).contains(&z) {
                rows.soffit_patina
            } else {
                rows.trim
            });
        }
        let canopy_arch = 322 - nu;
        if z >= canopy_arch {
            return Some(if pad == 0 && x >= 5 && z < canopy_arch + 3 {
                rows.soffit_patina
            } else {
                rows.trim
            });
        }
        if pad == 0 && (298..308).contains(&z) && nu >= 8 && x < 7 {
            return Some(rows.trim);
        }
        if (6..12).contains(&x) && (9..19).contains(&niche) && z < 298 {
            return Some(rows.trim);
        }
        return Some(if pad > 0 { rows.ashlar } else { AIR });
    }
    if pad == 0 {
        let skin_d = x.min(y - SOUTH_TOWER_Y_LO).min(NORTH_TOWER_Y_HI - 1 - y);
        return Some(ashlar_skin_at(
            x,
            y,
            z,
            skin_d,
            (324..328).contains(&z),
            rows,
        ));
    }
    Some(rows.ashlar)
}

fn grande_galerie_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if (-132..132).contains(&y) {
        if !(8 - pad..34 + pad).contains(&x) {
            return None;
        }
        if !(668 + pad..876 - pad).contains(&z) {
            if pad == 0
                && z == 667
                && (9..=10).contains(&x)
                && (15..=16).contains(&(y + 132).rem_euclid(33))
            {
                return Some(rows.facade_flood);
            }
            return Some(rows.trim);
        }
        let col_u = (y + 132).rem_euclid(33);
        let cu = col_u - 16;
        let su = cu.abs();
        if !(3 + pad..30 - pad).contains(&col_u) {
            return Some(if pad == 0 && (810..814).contains(&z) {
                rows.soffit_patina
            } else {
                rows.trim
            });
        }
        if z < 846 {
            let sub_arch = 844 - (su * 28) / 13;
            if z < sub_arch - pad {
                if pad == 0 && (812..824).contains(&z) && su >= 9 {
                    return Some(rows.trim);
                }
                return Some(AIR);
            }
            return Some(if pad == 0 && z < sub_arch + 2 && (12..28).contains(&x) {
                rows.soffit_patina
            } else {
                rows.trim
            });
        }
        let dz_oc = z - 860;
        if pad == 0 && cu * cu + dz_oc * dz_oc < 7 * 7 {
            return Some(AIR);
        }
        return Some(rows.trim);
    }
    if (-340..-148).contains(&y) {
        return tower_grande_galerie_bay_at(x, y, -340, -148, z, pad, rows);
    }
    if (148..372).contains(&y) {
        return tower_grande_galerie_bay_at(x, y, 148, 372, z, pad, rows);
    }
    if x < 82 + pad {
        if !(662..886).contains(&z) {
            return Some(rows.trim);
        }
        if pad == 0 {
            let skin_d = x.min(y - SOUTH_TOWER_Y_LO).min(NORTH_TOWER_Y_HI - 1 - y);
            return Some(ashlar_skin_at(
                x,
                y,
                z,
                skin_d,
                (880..886).contains(&z),
                rows,
            ));
        }
        return Some(rows.ashlar);
    }
    tower_middle_chamber_at(x, y, z, pad, rows)
}

/// Evaluates the upper West Front (`x in [-20, 296)`, `z in [236, 1,422]`).
pub fn west_facade_upper_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if let Some(m) = north_tower_stair_at(x, y, z, pad, rows) {
        return Some(m);
    }
    if z < GROUND_STORY_TOP_Z
        || z > TOURELLE_TOP_Z + pad
        || !(WEST_OUTER_X - 20 - pad..WEST_MASSIF_END_X + pad).contains(&x)
        || !(SOUTH_TOWER_Y_LO - 20 - pad..NORTH_TOWER_Y_HI + 20 + pad).contains(&y)
    {
        return None;
    }
    if z <= 246 + pad
        && x < WEST_INNER_X
        && let Some(m) = virgin_portal_gable_at(x, y, z, pad, rows)
    {
        return Some(m);
    }
    if z >= CHIMERA_GALLERY_Z {
        if y < -132 + pad {
            return upper_bell_tower_at(x, y, SOUTH_TOWER_Y_LO, -132, z, pad, rows);
        }
        if y >= 132 - pad {
            return upper_bell_tower_at(x, y, 132, NORTH_TOWER_Y_HI, z, pad, rows);
        }
        if z > TOWER_TOP_Z + pad {
            return None;
        }
        if let Some(m) = chimera_pedestal_at(x, y, z, pad, rows) {
            return Some(m);
        }
        if z < 948 + pad && ((4 - pad..18 + pad).contains(&x) || (82 - pad..96 + pad).contains(&x))
        {
            if pad == 0
                && (926..942).contains(&z)
                && ((6..16).contains(&x) || (84..94).contains(&x))
                && quatrefoil_balustrade_air(y, z - 926)
            {
                return Some(AIR);
            }
            return Some(rows.trim);
        }
        return None;
    }
    if x < WEST_OUTER_X {
        return west_upper_buttresses_at(x, y, z, pad, rows);
    }
    if !(SOUTH_TOWER_Y_LO - pad..NORTH_TOWER_Y_HI + pad).contains(&y) {
        return None;
    }
    if z >= 364
        && x < WEST_INNER_X + 8
        && (-132..132).contains(&y)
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
    if z < 336 {
        return galerie_des_rois_at(x, y, z, pad, rows);
    }
    if z < 652 {
        return west_rose_story_at(x, y, z, pad, rows);
    }
    if z >= 896 {
        if x < 96 || !(-132..132).contains(&y) {
            if z >= 916 {
                return Some(rows.trim);
            }
            if pad == 0 {
                let skin_d = x.min(y - SOUTH_TOWER_Y_LO).min(NORTH_TOWER_Y_HI - 1 - y);
                return Some(ashlar_skin_at(x, y, z, skin_d, z < 900, rows));
            }
            return Some(rows.ashlar);
        }
        return None;
    }
    grande_galerie_at(x, y, z, pad, rows)
}

fn tower_middle_chamber_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    let (y_lo, y_hi) = if y < 0 {
        (SOUTH_TOWER_Y_LO, -124)
    } else {
        (124, NORTH_TOWER_Y_HI)
    };
    let x_hi = WEST_MASSIF_END_X - 8;
    if y < y_lo - pad || y >= y_hi + pad || x >= x_hi + pad {
        return None;
    }
    let dx_w = (x - WEST_OUTER_X).max(0);
    let dx_e = (x_hi - 1) - x;
    let dy_s = y - y_lo;
    let dy_n = (y_hi - 1) - y;
    let edge = dx_w.min(dx_e).min(dy_s).min(dy_n);
    if edge < 24 + pad {
        if pad == 0 {
            return Some(ashlar_skin_at(
                x,
                y,
                z,
                edge,
                (640..646).contains(&z) || (880..886).contains(&z),
                rows,
            ));
        }
        return Some(rows.ashlar);
    }
    Some(AIR)
}

/// Evaluates the upper North and South Transept facades (`x in [1,252, 1,580)`, `|y| in [504, 536)`).
pub fn transept_rose_facade_at(
    x: i32,
    y: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    let ay = y.abs();
    if z < GROUND_STORY_TOP_Z
        || z > TRANSEPT_GABLE_STATUE_TOP_Z + pad
        || !(CROSSING_START_X - 28 - pad..CROSSING_END_X + 28 + pad).contains(&x)
        || !(TRANSEPT_INNER_Y - pad..TRANSEPT_OUTER_Y + 12 + pad).contains(&ay)
    {
        return None;
    }

    let ux = (x - CROSSING_MID_X).abs();
    if z > 748 + pad {
        let on_pedestal = z <= 756 + pad
            && ux <= 4 + pad
            && (TRANSEPT_OUTER_Y - 12 - pad..TRANSEPT_OUTER_Y - 1 + pad).contains(&ay);
        let on_statue = ux <= 3 + pad
            && (TRANSEPT_OUTER_Y - 10 - pad..TRANSEPT_OUTER_Y - 3 + pad).contains(&ay);
        return (on_pedestal || on_statue).then_some(rows.trim);
    }
    if ux >= 136 - pad && ux <= 164 + pad && ay <= TRANSEPT_OUTER_Y + 10 + pad {
        if z < 680 {
            if pad == 0 {
                let skin_d = (164 - ux).min(TRANSEPT_OUTER_Y + 10 - ay).max(0);
                return Some(ashlar_skin_at(
                    x,
                    y,
                    z,
                    skin_d,
                    (674..680).contains(&z),
                    rows,
                ));
            }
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

    if z >= VAULT_CROWN_Z + 8 {
        let gable_top = 748 - (ux * 80) / 140 + pad;
        if z > gable_top {
            return None;
        }
        if z >= gable_top - 6 {
            return Some(rows.trim);
        }
        let depth = (TRANSEPT_OUTER_Y - 1 - ay).max(0);
        if let Some(m) =
            quatrefoil_oculus_at(x - CROSSING_MID_X, z - 702, (7, 7), (depth, 10), pad, rows)
        {
            return Some(m);
        }
        if pad == 0 {
            return Some(ashlar_skin_at(x, y, z, depth, z >= gable_top - 9, rows));
        }
        return Some(rows.ashlar);
    }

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

    if (350..358).contains(&z) || z >= 656 {
        return Some(rows.trim);
    }
    if pad == 0 {
        let skin_d = (TRANSEPT_OUTER_Y - 1 - ay).max(0);
        return Some(ashlar_skin_at(
            x,
            y,
            z,
            skin_d,
            (346..350).contains(&z) || (652..656).contains(&z),
            rows,
        ));
    }
    Some(rows.ashlar)
}
