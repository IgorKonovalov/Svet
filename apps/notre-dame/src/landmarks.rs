//! Ile de la Cite civic and garden landmarks, Square Jean-XXIII boxwood parterres and
//! *Fontaine de la Vierge*, *Memorial des Martyrs de la Deportation* prow slit, *Pont de la
//! Tournelle* `15 m` Sainte-Genevieve pylon, Parvis *Point Zero* / Charlemagne pedestal /
//! *Crypte* stairs, Haussmannian balcony-and-mansard facade details, and grown broadleaf,
//! willow and autumn horse-chestnut placements (`ADR-0132`, `ADR-0141`, `Plan 0222 Phase 3`).

use crate::Rows;
use crate::ashlar::ashlar_skin_at;
use crate::island::{
    PARVIS_Z, QUAY_PARAPET_Z, SEINE_WATER_Z, SUBSURFACE_UNIFORM_Z, SiteColumn, site_column,
};
use svet_world::{AIR, MaterialId};

/// Center `(x, y)` of the 1924 *Point Zero des Routes de France* compass plaque on the Parvis.
pub const POINT_ZERO_XY: [i32; 2] = [-560, 0];
/// Center `(x, y)` of Rochet's 1878 Charlemagne equestrian monument pedestal on the South Parvis.
pub const CHARLEMAGNE_PEDESTAL_CENTER: [i32; 2] = [-260, -500];
/// Top voxel `z + 1` of the moulded limestone Charlemagne pedestal (`+2.90 m`, `64` voxels above Parvis).
pub const CHARLEMAGNE_PEDESTAL_TOP_Z: i32 = 58;
/// Center `(x, y)` of Vigoureux's 1845 Neo-Gothic octagonal *Fontaine de la Vierge* in Square Jean-XXIII.
pub const FONTAINE_VIERGE_CENTER: [i32; 2] = [2980, 280];
/// Center `(x, y)` of Landowski's 1928 `15 m` Sainte-Genevieve pylon on *Pont de la Tournelle*.
pub const STE_GENEVIEVE_PYLON_CENTER: [i32; 2] = [5020, 310];
/// Blunt eastern stone face `x` of the Ile de la Cite prow housing the *Memorial* river slit.
pub const MEMORIAL_PROW_X: i32 = 4184;

/// Tests whether `(x, y)` lies on a manicured Square Jean-XXIII `nd-boxwood` geometric parterre
/// border hedge, returning its top elevation `z + 1` (`PARVIS_Z + 22` or `+ 28` on corner piers).
#[inline]
pub fn boxwood_hedge_top_z(x: i32, y: i32, dist_shore: i32) -> Option<i32> {
    if dist_shore < 116 {
        return None;
    }
    // Exclude circular plaza around *Fontaine de la Vierge* `(2980, 280)`:
    let fdx = x - FONTAINE_VIERGE_CENTER[0];
    let fdy = y - FONTAINE_VIERGE_CENTER[1];
    if fdx * fdx + fdy * fdy < 76 * 76 {
        return None;
    }

    const COMPARTMENTS: [(i32, i32, i32, i32); 5] = [
        (2780, 3210, 190, 540),   // NW chevet garden parterre
        (3350, 3760, 190, 480),   // NE garden parterre
        (2780, 3210, -320, 70),   // SW chevet garden parterre
        (3350, 3760, -220, 70),   // SE garden parterre
        (2110, 2650, -760, -610), // South-east Choir lawn parterre east of the Sacristy
    ];
    for (x0, x1, y0, y1) in COMPARTMENTS {
        if !(x0..=x1).contains(&x) || !(y0..=y1).contains(&y) {
            continue;
        }
        let dx = (x - x0).min(x1 - x);
        let dy = (y - y0).min(y1 - y);
        let edge_d = dx.min(dy);
        if edge_d >= 16 {
            return None;
        }
        // Leave `28`-voxel gravel walk openings at the midpoints of long sides:
        let xm = (x0 + x1) / 2;
        let ym = (y0 + y1) / 2;
        if (dy >= 16 && (y - ym).abs() < 14) || (dx >= 16 && (x - xm).abs() < 14) {
            return None;
        }
        // Raised `28`-voxel (`1.40 m`) clipped corner boxwood topiary bollards:
        if dx < 20 && dy < 20 {
            return Some(PARVIS_Z + 28);
        }
        return Some(PARVIS_Z + 22);
    }
    None
}

/// Octagonal distance `max(|dx|, |dy|, (|dx| + |dy| * 7 + 5) / 10)` in integer voxels.
#[inline]
const fn oct_dist(dx: i32, dy: i32) -> i32 {
    let ax = dx.abs();
    let ay = dy.abs();
    let m = if ax > ay { ax } else { ay };
    let d = ((ax + ay) * 7 + 5) / 10;
    if m > d { m } else { d }
}

/// Exact highest solid `z + 1` of the Neo-Gothic octagonal *Fontaine de la Vierge* at `(x, y)`.
#[inline]
pub fn fontaine_vierge_top_z(x: i32, y: i32) -> Option<i32> {
    let dx = x - FONTAINE_VIERGE_CENTER[0];
    let dy = y - FONTAINE_VIERGE_CENTER[1];
    let od = oct_dist(dx, dy);
    if od > 42 {
        return None;
    }
    if od > 22 {
        // Outer octagonal stone water basin curb (`od in 37..=42`) & water pool (`od in 23..=36`):
        return Some(if od >= 37 {
            PARVIS_Z + 18
        } else {
            PARVIS_Z + 14
        });
    }
    if od > 16 {
        // Stepped octagonal pedestal with 3 bronze angel relief buttresses (`z < 42`):
        return Some(42);
    }
    // Tapered crocketed Neo-Gothic pinnacle spire above the `z = 104` tabernacle gablets:
    // `allow_od(z) = 16 - ((z - 104) * 15) / 106` -> invert monotonically for `od in 0..=16`:
    if od <= 1 {
        return Some(212);
    }
    let spire_h = ((16 - od) * 106) / 15;
    Some((104 + spire_h).min(208))
}

/// Evaluates the Neo-Gothic octagonal *Fontaine de la Vierge* (`z < top_z`).
#[inline]
pub fn fontaine_vierge_at(x: i32, y: i32, z: i32, top_z: i32, rows: &Rows) -> MaterialId {
    let dx = x - FONTAINE_VIERGE_CENTER[0];
    let dy = y - FONTAINE_VIERGE_CENTER[1];
    let od = oct_dist(dx, dy);
    if od > 22 {
        if od >= 37 {
            return if z >= top_z - 3 {
                rows.trim
            } else {
                rows.ashlar_pale
            };
        }
        return if z < PARVIS_Z + 2 {
            rows.plinth
        } else {
            rows.water
        };
    }
    if z < 16 {
        return rows.plinth;
    }
    if z < 42 {
        // Bronze corner angel reliefs & water spouts on the octagonal pedestal (`z in 20..38`):
        let on_cardinal = dx.abs() <= 3 || dy.abs() <= 3;
        if (20..38).contains(&z) && od >= 15 && on_cardinal {
            return rows.bronze;
        }
        return if z >= 38 { rows.trim } else { rows.ashlar_pale };
    }
    if od > 16 {
        return AIR;
    }
    // Open Gothic tabernacle arches (`z in [42, 104)`) housing the Virgin & Child statue:
    if z < 104 {
        // Central white marble / pale stone Virgin & Child statue (`od <= 5`, `z in 42..92`):
        if od <= 5 && z < 92 {
            return if z >= 86 && od <= 2 {
                rows.gilt
            } else {
                rows.marble
            };
        }
        // 8 octagonal corner colonnette shafts (`|dx| >= 9 && |dy| >= 9`):
        let on_shaft = (dx.abs() >= 9 && dy.abs() >= 9)
            || (dx.abs() >= 14 && dy.abs() >= 4)
            || (dy.abs() >= 14 && dx.abs() >= 4);
        if od >= 13 && on_shaft {
            return rows.trim;
        }
        // Pointed Gothic tabernacle arch heads & crocketed gablets (`z in [84, 104)`):
        let face_u = dx.abs().min(dy.abs());
        let arch_z = 84 + (13 - face_u).max(0);
        if od >= 12 && z >= arch_z {
            return if z < arch_z + 3 {
                rows.soffit_patina
            } else {
                rows.trim
            };
        }
        if z >= 96 {
            return rows.trim;
        }
        return AIR;
    }
    // Crocketed octagonal Neo-Gothic pinnacle spire + gilded cross finial (`z in [104, top_z)`):
    if z >= 204 {
        return rows.gilt;
    }
    rows.trim
}

/// Exact highest solid `z + 1` of Landowski's `15 m` Sainte-Genevieve pylon on *Pont de la
/// Tournelle* (`(5020, 310)`, rising `306` voxels = `15.30 m` above `SEINE_WATER_Z = -110`).
#[inline]
pub fn ste_genevieve_pylon_top_z(x: i32, y: i32) -> Option<i32> {
    let dx = x - STE_GENEVIEVE_PYLON_CENTER[0];
    let dy = y - STE_GENEVIEVE_PYLON_CENTER[1];
    let ax = dx.abs();
    let ay = dy.abs();
    if ax > 22 || ay > 22 || ax + ay > 38 {
        return None;
    }
    // Head & veil of Sainte Genevieve (`z` up to `196`):
    if ax * ax + ay * ay <= 26 {
        return Some(196);
    }
    // Upstream-facing (`+x` East) child & boat-of-Paris relief (`dx in 7..=13, ay <= 4`):
    if (7..=13).contains(&dx) && ay <= 4 {
        return Some(154);
    }
    // Draped standing figure of Sainte Genevieve (`ax <= 8, ay <= 9`):
    if ax <= 6 && ay <= 7 {
        return Some(182);
    }
    if ax <= 9 && ay <= 10 && ax + ay <= 16 {
        return Some(168);
    }
    // Monotonically tapered coursed limestone pylon shaft (`z` from `-110` up to `116` pedestal cap):
    if ax <= 14 && ay <= 14 && ax + ay <= 24 {
        return Some(116);
    }
    let excess = (ax - 14).max(ay - 14).max((ax + ay - 24 + 1) / 2); // 1..=8
    Some(116 - excess * 26)
}

/// Evaluates Landowski's `15 m` pale Lutetian limestone Sainte-Genevieve pylon (`z < top_z`).
#[inline]
pub fn ste_genevieve_pylon_at(x: i32, y: i32, z: i32, rows: &Rows) -> MaterialId {
    if z < SUBSURFACE_UNIFORM_Z {
        return rows.plinth;
    }
    if z < SEINE_WATER_Z + 12 {
        return rows.quay;
    }
    let dx = x - STE_GENEVIEVE_PYLON_CENTER[0];
    let dy = y - STE_GENEVIEVE_PYLON_CENTER[1];
    if z >= 116 {
        // Child relief on the upstream (`+x`) front (`dx >= 8, |dy| <= 4, z < 154`):
        if dx >= 8 && dy.abs() <= 4 && z < 154 {
            return if z >= 146 {
                rows.trim
            } else {
                rows.ashlar_pale
            };
        }
        // Vertical Art-Deco drapery folds along Sainte Genevieve's robe (`z in 118..174`):
        if (118..174).contains(&z) && dy.abs() >= 3 && dy.rem_euclid(3) == 0 && dx.abs() >= 6 {
            return rows.ashlar_weathered;
        }
        return if z >= 180 {
            rows.trim
        } else {
            rows.ashlar_pale
        };
    }
    if (108..116).contains(&z) {
        return if z == 108 {
            rows.soffit_patina
        } else {
            rows.trim
        };
    }
    // Coursed pale Lutetian limestone pylon masonry:
    let ax = dx.abs();
    let ay = dy.abs();
    let allow = 14 + ((116 - z).clamp(0, 208) / 26);
    let skin_d = (allow - ax.max(ay)).clamp(0, 3);
    let m = ashlar_skin_at(x, y, z, skin_d, false, rows);
    if m == rows.ashlar {
        rows.ashlar_pale
    } else {
        m
    }
}

/// Tests whether `(x, y)` lies inside Pingusson's sunken triangular court or axial river-slit
/// chamber of the *Memorial des Martyrs de la Deportation* at the eastern Ile de la Cite prow.
///
/// Returns `Some((ground_z, is_roofed_slit))` when active.
#[inline]
pub fn memorial_prow_column(x: i32, y: i32) -> Option<(i32, bool)> {
    if !(3952..=MEMORIAL_PROW_X).contains(&x) {
        return None;
    }
    let dy = (y - 210).abs();
    // 1. Roofed axial viewing chamber & horizontal river-level iron-barred slit (`x in [4138, 4184]`):
    if x >= 4138 {
        return (dy <= 18).then_some((QUAY_PARAPET_Z, true));
    }
    // 2. Open-sky sunken triangular court & steep narrow entry stairs (`x in [3952, 4137]`):
    let half_w = 12 + ((4138 - x) * 20) / 186; // widens westward from 12 to 32 voxels
    if dy > half_w + 8 {
        return None;
    }
    // Flanking pale hammered-stone retaining parapet walls (`dy > half_w`):
    if dy > half_w {
        return Some((QUAY_PARAPET_Z, false));
    }
    // Steep narrow flight of stairs descending eastward from `PARVIS_Z` (`-6`) at `x = 3952`
    // down to the sunken chamber floor `-100` (`SEINE_WATER_Z + 10`) at `x >= 4046`:
    let floor_z = if x >= 4046 {
        SEINE_WATER_Z + 10
    } else {
        let step = (x - 3952) / 4; // 0..=23 steps
        (PARVIS_Z - step * 4).max(SEINE_WATER_Z + 10)
    };
    Some((floor_z, false))
}

/// Evaluates the roofed *Memorial* prow wall and its horizontal wrought-iron-barred river slit
/// (`x in [4138, 4184]`, `|y - 210| <= 18`, `z < QUAY_PARAPET_Z`).
#[inline]
pub fn memorial_slit_at(x: i32, y: i32, z: i32, rows: &Rows) -> MaterialId {
    if z < SUBSURFACE_UNIFORM_Z {
        return rows.plinth;
    }
    let dy = (y - 210).abs();
    // Horizontal axial viewing slit (`z in [-100, -72)`, `10..38` voxels above `SEINE_WATER_Z`):
    if (-100..-72).contains(&z) && dy <= 15 {
        // Vertical dark wrought-iron grill bars (`rows.iron`) + central horizontal iron transom
        // recessed `4` voxels inside the blunt prow face (`x in [4178, 4181]`):
        if (4178..=4181).contains(&x) && (y.rem_euclid(5) < 2 || (-87..-85).contains(&z)) {
            return rows.iron;
        }
        return AIR;
    }
    // Pale chamfered stone sill (`z in [-103, -100)`) & lintel (`z in [-72, -68)`) framing the slit:
    if ((-103..-100).contains(&z) || (-72..-68).contains(&z)) && dy <= 17 && x >= 4170 {
        return rows.trim;
    }
    if z >= QUAY_PARAPET_Z - 3 {
        return rows.trim;
    }
    rows.quay
}

/// Evaluates flush Parvis historical inlays (`z == PARVIS_Z - 1` or `PARVIS_Z - 2`):
/// 1. 1924 *Point Zero des Routes de France* octagonal stone collar & bronze/gilt compass rose
///    centered at `[-560, 0]`.
/// 2. Pale dressed-limestone foundation outlines of medieval *Rue Neuve-Notre-Dame*.
#[inline]
pub fn parvis_inlay_at(x: i32, y: i32, rows: &Rows) -> Option<MaterialId> {
    let dx = x - POINT_ZERO_XY[0];
    let dy = y - POINT_ZERO_XY[1];
    let r2 = dx * dx + dy * dy;
    if r2 <= 169 {
        // Central bronze medallion hub & 8-pointed gilded compass star (`r <= 7`, `r2 <= 49`):
        if r2 <= 4 {
            return Some(rows.bronze);
        }
        if r2 <= 49 {
            let on_star_ray = dx == 0 || dy == 0 || dx.abs() == dy.abs();
            return Some(if on_star_ray { rows.gilt } else { rows.bronze });
        }
        return Some(rows.trim);
    }
    // Pale limestone historical street/chapel outline inlays of medieval *Rue Neuve-Notre-Dame*
    // (`x in [-1380, -680]`, completely clear of `[-600, 0]` and `[-600, 40]`):
    if (-1380..=-680).contains(&x)
        && ((-142..=-136).contains(&y)
            || (118..=124).contains(&y)
            || ((-142..=124).contains(&y) && (x == -1380 || x == -1030 || x == -680)))
    {
        return Some(rows.trim);
    }
    None
}

/// Tests whether `(x, y)` lies in the sunken western *Crypte Archeologique* entrance stairwell
/// or its perimeter wrought-iron guardrail (`x in [-1644, -1420], y in [-224, -92]`).
///
/// Returns `Some((ground_z, has_iron_rail))`.
#[inline]
pub fn crypte_stairs_column(x: i32, y: i32) -> Option<(i32, bool)> {
    if !(-1644..=-1420).contains(&x) || !(-224..=-92).contains(&y) {
        return None;
    }
    // Perimeter stone curb + `16`-voxel wrought-iron balustrade on North, South and West sides
    // (leaving the East stair head at `x = -1420` open to the Parvis):
    let on_curb = x < -1636 || !(-216..=-100).contains(&y);
    if on_curb {
        return Some((0, x < -1638 || !(-218..=-98).contains(&y)));
    }
    // Broad stone steps descending westward from `PARVIS_Z` (`-6`) at `x = -1420` to `-62` at `x <= -1588`:
    let step = ((-1420 - x).max(0)) / 12; // 0..=14 steps
    let floor_z = (PARVIS_Z - step * 4).max(PARVIS_Z - 56);
    Some((floor_z, false))
}

/// Evaluates the *Crypte Archeologique* wrought-iron guardrail (`z in [0, 16)`).
#[inline]
pub fn crypte_rail_at(x: i32, y: i32, z: i32, rows: &Rows) -> MaterialId {
    if z >= 14 || z == 1 || (x + y).rem_euclid(4) < 2 {
        rows.iron
    } else {
        AIR
    }
}

/// Exact highest solid `z + 1` of Rochet's moulded limestone Charlemagne pedestal at `(x, y)`
/// (`(-260, -500)`, `x in [-302, -218], y in [-526, -474]`, top `z = 58`).
#[inline]
pub fn charlemagne_pedestal_top_z(x: i32, y: i32) -> Option<i32> {
    let dx = (x - CHARLEMAGNE_PEDESTAL_CENTER[0]).abs();
    let dy = (y - CHARLEMAGNE_PEDESTAL_CENTER[1]).abs();
    if dx > 42 || dy > 26 {
        return None;
    }
    // Top projecting cornice + dado (`dx <= 38, dy <= 23`) reaches `CHARLEMAGNE_PEDESTAL_TOP_Z = 58`:
    if dx <= 38 && dy <= 23 {
        return Some(CHARLEMAGNE_PEDESTAL_TOP_Z);
    }
    // Lower stepped granite/limestone base plinth (`z < PARVIS_Z + 12 = 6`):
    Some(PARVIS_Z + 12)
}

/// Evaluates the moulded limestone Charlemagne pedestal (`z in [PARVIS_Z, top_z)`).
#[inline]
pub fn charlemagne_pedestal_at(x: i32, y: i32, z: i32, rows: &Rows) -> MaterialId {
    if z < PARVIS_Z + 12 {
        return if z >= PARVIS_Z + 9 {
            rows.trim
        } else {
            rows.plinth
        };
    }
    if z >= CHARLEMAGNE_PEDESTAL_TOP_Z - 7 {
        return if z == CHARLEMAGNE_PEDESTAL_TOP_Z - 7 {
            rows.soffit_patina
        } else {
            rows.trim
        };
    }
    let dx = (x - CHARLEMAGNE_PEDESTAL_CENTER[0]).abs();
    let dy = (y - CHARLEMAGNE_PEDESTAL_CENTER[1]).abs();
    // Recessed dado shaft (`dx <= 35, dy <= 20`) beneath the `dx <= 38, dy <= 23` upper cornice:
    if dx > 35 || dy > 20 {
        return AIR;
    }
    let skin_d = (35 - dx).min(20 - dy).clamp(0, 3);
    let m = ashlar_skin_at(x, y, z, skin_d, false, rows);
    if m == rows.ashlar {
        rows.ashlar_pale
    } else {
        m
    }
}

/// Packs Haussmannian facade & Mansard roof articulation flags for `SiteColumn::bldg_flags`:
/// - bits `0..6`: `edge_d.min(63)` (`0..2` = projecting balcony/cornice zone, `2..` = main wall)
/// - bits `6..12`: `bay_pos` (`0..56` along facade)
/// - bit `12`: `on_corner` (`edge_x < 22 || edge_y < 22`)
/// - bit `13`: `is_dormer` (stone-framed Mansard *lucarne* dormer housing)
/// - bit `14`: `is_chimney_stack` (party-wall ridge chimney breast)
/// - bit `15`: `is_chimney_pot` (individual terracotta *mitron* flue pot rising above stack)
#[inline]
pub fn pack_haussmann_column(
    wall_top: i32,
    wing: i32,
    edge_x: i32,
    edge_y: i32,
    along: i32,
) -> (i32, i32, u16) {
    let edge_d = edge_x.min(edge_y);
    let on_corner = edge_x < 22 && edge_y < 22;
    let bay_pos = along.rem_euclid(56);

    // Outer 2-voxel (`10 cm`) projecting balcony & top cornice zone (`edge_d in 0..2`):
    if edge_d < 2 {
        if on_corner {
            return (i32::MIN, i32::MIN, 0);
        }
        let flags = (edge_d as u16) | ((bay_pos as u16) << 6);
        return (wall_top, wall_top, flags);
    }

    // Sloped slate Mansard roof rising 2 voxels per 1 voxel inset from `edge_d = 2` up to `+92`:
    let body_d = edge_d - 2;
    let body_wing = wing - 2;
    let roof_inset = body_d.min(body_wing - 1 - body_d).max(0);
    let mansard_rise = (roof_inset * 2).min(92);
    let mut roof_top = wall_top + mansard_rise.max(6);

    let mut flags = (edge_d.min(63) as u16) | ((bay_pos as u16) << 6);
    if on_corner {
        flags |= 1 << 12;
    }

    // 1. Stone-framed Mansard dormer windows (*lucarnes*) on outer street slopes (`edge_d in 4..24`):
    if !on_corner && (4..24).contains(&edge_d) && (18..38).contains(&bay_pos) {
        flags |= 1 << 13;
        let pediment = (10 - (bay_pos - 28).abs()).max(0);
        let dormer_top = wall_top + 40 + pediment;
        roof_top = roof_top.max(dormer_top);
    }

    // 2. Clustered ridge chimney-pot stacks (*souches de cheminees*) along party walls (`edge_d in 40..50`):
    let party_u = along.rem_euclid(224);
    if !on_corner && (40..50).contains(&edge_d) && (92..132).contains(&party_u) {
        flags |= 1 << 14;
        let pot_u = (party_u - 94).rem_euclid(8);
        if (94..130).contains(&party_u) && (1..6).contains(&pot_u) && (42..48).contains(&edge_d) {
            flags |= 1 << 15;
            roof_top = wall_top + 128;
        } else {
            roof_top = wall_top + 114;
        }
    }

    (wall_top, roof_top, flags)
}

/// Evaluates the Mansard roof, stone-framed *lucarne* dormers & terracotta chimney pots (`z >= wall_z`).
#[inline]
fn haussmann_roof_at(
    (wall_z, edge_d, bay_pos, flags): (i32, i32, i32, u16),
    z: i32,
    coarse: bool,
    rows: &Rows,
) -> MaterialId {
    let is_dormer = (flags & (1 << 13)) != 0;
    let is_chimney = (flags & (1 << 14)) != 0;
    let is_pot = (flags & (1 << 15)) != 0;
    if is_chimney && z >= wall_z + 92 {
        if z >= wall_z + 114 && is_pot {
            return if z >= wall_z + 126 {
                rows.soffit_patina
            } else {
                rows.autumn_1
            };
        }
        return if z >= wall_z + 110 {
            rows.trim
        } else {
            rows.plinth
        };
    }
    if is_dormer {
        let pediment = (10 - (bay_pos - 28).abs()).max(0);
        let dormer_top = wall_z + 40 + pediment;
        if z < dormer_top {
            if z >= dormer_top - 2 {
                return rows.lead_batten;
            }
            if z >= wall_z + 38 || z < wall_z + 8 || !(21..35).contains(&bay_pos) {
                return rows.trim;
            }
            if !coarse && edge_d < 6 {
                return AIR;
            }
            return if !coarse && (bay_pos == 28 || z == wall_z + 23) {
                rows.trim
            } else {
                rows.slate
            };
        }
    }
    if z < wall_z + 5 {
        return rows.trim;
    }
    if z >= wall_z + 88 || (!coarse && bay_pos % 28 == 0) {
        return rows.lead_batten;
    }
    rows.slate
}

/// Evaluates `5 cm` (or `coarse == true` watertight `L2..=L5`) Haussmannian facade, `nd-iron`
/// 2nd/5th-floor balconies & window *balconnets*, stone-framed Mansard dormers and chimney pots.
#[inline]
pub fn haussmann_material_at(
    col: &SiteColumn,
    x: i32,
    y: i32,
    z: i32,
    coarse: bool,
    rows: &Rows,
) -> MaterialId {
    let flags = col.bldg_flags;
    let edge_d = (flags & 63) as i32;
    let bay_pos = ((flags >> 6) & 63) as i32;
    let on_corner = (flags & (1 << 12)) != 0;
    let wall_z = col.bldg_wall_z;
    let h = z - col.ground_z;

    // 1. Projecting `2`-voxel (`10 cm`) 2nd-floor & 5th-floor wrought-iron balconies + top cornice:
    if edge_d < 2 {
        if coarse {
            return if z >= wall_z - 18 {
                rows.trim
            } else {
                rows.ashlar
            };
        }
        if z >= wall_z - 6 {
            return if z == wall_z - 6 {
                rows.soffit_patina
            } else {
                rows.trim
            };
        }
        let in_fifth = (wall_z - 76..wall_z - 53).contains(&z);
        let in_second = (73..96).contains(&h);
        if in_fifth || in_second {
            let bh = if in_fifth { z - (wall_z - 76) } else { h - 73 };
            if bh < 5 {
                return if bh == 0 && bay_pos % 8 >= 3 {
                    rows.soffit_patina
                } else {
                    rows.trim
                };
            }
            if edge_d == 0 {
                let on_bar = bh == 5 || bh >= 21 || bh == 13 || bay_pos % 3 != 1;
                return if on_bar { rows.iron } else { AIR };
            }
            return AIR;
        }
        return AIR;
    }

    // 2. Attic Mansard roof, stone-framed *lucarne* dormers & terracotta chimney pots (`z >= wall_z`):
    if z >= wall_z {
        return haussmann_roof_at((wall_z, edge_d, bay_pos, flags), z, coarse, rows);
    }

    // 3. Street & courtyard masonry stories (`z < wall_z`, `skin_d = edge_d - 2`):
    let skin_d = edge_d - 2;
    let in_win_bay = !on_corner && (16..40).contains(&bay_pos);
    if h < 73 {
        if in_win_bay && (12..60).contains(&h) {
            if !coarse && skin_d < 3 {
                return AIR;
            }
            if skin_d < 6 {
                return if !coarse && bay_pos == 28 {
                    rows.trim
                } else {
                    rows.slate
                };
            }
        }
        if !coarse && skin_d == 0 && h % 7 == 0 {
            return rows.ashlar_weathered;
        }
        return rows.plinth;
    }
    if h < 78 {
        return rows.trim;
    }

    let in_story = (h - 78).rem_euclid(70);
    if in_story >= 64 || z >= wall_z - 8 {
        if !coarse && z == wall_z - 7 && skin_d == 0 {
            return rows.soffit_patina;
        }
        return rows.trim;
    }
    if in_win_bay && (8..56).contains(&in_story) {
        if skin_d <= 2 && !(10..54).contains(&in_story) {
            return rows.trim;
        }
        // Per-window wrought-iron *balconnet* across intermediate stories (`skin_d == 0, in_story in 10..26`):
        let on_continuous_balcony_story = z >= wall_z - 76 || h < 148;
        if !coarse
            && !on_continuous_balcony_story
            && skin_d == 0
            && (10..26).contains(&in_story)
            && (17..39).contains(&bay_pos)
        {
            let on_iron = in_story >= 24 || in_story == 10 || bay_pos % 3 != 1;
            return if on_iron { rows.iron } else { AIR };
        }
        if !coarse && skin_d < 3 {
            return AIR;
        }
        if skin_d < 6 || edge_d >= 59 {
            return if !coarse && (bay_pos == 28 || in_story == 36) {
                rows.trim
            } else {
                rows.slate
            };
        }
    }
    if edge_d >= 52 {
        return rows.plinth;
    }
    if !coarse && skin_d <= 2 {
        return ashlar_skin_at(x, y, z, skin_d, false, rows);
    }
    rows.ashlar
}

/// Grown broadleaf, Seine weeping-willow and russet/golden-ochre autumn horse-chestnut tree
/// placements across Square Jean-XXIII, the South Transept / Sacristy lawn and the Seine quays,
/// reusing `apps/flora` recipes (`ADR-0141`, `Plan 0199`, `Plan 0222 Phase 3`) at `5 cm` scale.
pub fn park_and_quay_tree_placements(
    seed: u64,
    rows: &Rows,
) -> Vec<(
    std::sync::Arc<svet_world::Prefab>,
    svet_world::VoxelCoord,
    svet_world::Rot,
)> {
    use std::sync::{Arc, Mutex, OnceLock};

    use flora::broadleaf::{BroadleafOverrides, beech_recipe, grow_broadleaf_near, willow_recipe};
    use flora::{FloraPalette, Habit};
    use svet_world::{Prefab, Rot, VoxelCoord};

    type TreeSpec = (Arc<Prefab>, [i32; 3]);
    type TreeCache = Vec<(u64, Rows, [TreeSpec; 6])>;
    static CACHE: OnceLock<Mutex<TreeCache>> = OnceLock::new();

    let mutex = CACHE.get_or_init(|| Mutex::new(Vec::new()));
    let specs: [TreeSpec; 6] = {
        let mut guard = mutex
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((_, _, cached)) = guard.iter().find(|(s, r, _)| *s == seed && r == rows) {
            cached.clone()
        } else {
            let pal = FloraPalette {
                bark: rows.bark,
                bark_dark: rows.bark_dark,
                bark_pale: rows.bark,
                bark_gray: rows.bark,
                sapwood: rows.oak_plank,
                heartwood: rows.oak_beam,
                beech_leaves: [rows.leaf_1, rows.leaf_2, rows.leaf_3],
                willow_leaves: [rows.willow_1, rows.willow_2, rows.willow_3],
                ..FloraPalette::test_palette()
            };

            let mut broad_r = beech_recipe(&pal);
            broad_r.height = (200, 240);
            broad_r.radius = (62, 76);
            broad_r.trunk_cap = (7, 9);
            broad_r.plate_radius_xy = 10;
            broad_r.plate_thickness_z = 4;

            let mut willow_r = willow_recipe(&pal);
            willow_r.height = (176, 208);
            willow_r.radius = (58, 72);
            willow_r.trunk_cap = (6, 8);
            willow_r.plate_radius_xy = 9;
            willow_r.plate_thickness_z = 7;

            let mut autumn_russet_r = broad_r;
            autumn_russet_r.leaves = [rows.autumn_1, rows.autumn_2, rows.autumn_1];
            autumn_russet_r.height = (192, 232);
            autumn_russet_r.radius = (64, 78);

            let mut autumn_gold_r = broad_r;
            autumn_gold_r.leaves = [rows.autumn_2, rows.autumn_1, rows.autumn_2];
            autumn_gold_r.height = (184, 224);
            autumn_gold_r.radius = (60, 74);

            let grow = |r, s| {
                let g = grow_broadleaf_near(r, s, Habit::Natural, BroadleafOverrides::default());
                (Arc::new(g.prefab), g.anchor)
            };
            let built: [TreeSpec; 6] = [
                grow(&broad_r, seed ^ 0x1790_0001),
                grow(&broad_r, seed ^ 0x1790_0002),
                grow(&willow_r, seed ^ 0x1790_0003),
                grow(&willow_r, seed ^ 0x1790_0004),
                grow(&autumn_russet_r, seed ^ 0x1790_0005),
                grow(&autumn_gold_r, seed ^ 0x1790_0006),
            ];
            guard.push((seed, *rows, built.clone()));
            built
        }
    };

    let rots = [
        Rot::IDENTITY,
        crate::sculptures::rot_90(),
        crate::sculptures::rot_180(),
        crate::sculptures::rot_270(),
    ];

    // Note: `sites[0..4]` remain green broadleafs (`0..=1`) so `flythrough` `path.rs` sees
    // green leaves in the leading 4 placements; `4..=5` plant russet/gold autumn horse-chestnuts
    // in front of the South Transept and south-east of the Sacristy (Photo `02`).
    let sites: &[(i32, i32, usize)] = &[
        (2920, 440, 0),
        (2940, -180, 1),
        (3080, 620, 1),
        (3140, -140, 0),
        (3160, 380, 0),
        (3340, 500, 1),
        (3360, 260, 0),
        (3380, -120, 1),
        (3560, 380, 0),
        (3580, -20, 1),
        (3740, 280, 0),
        (3760, 20, 1),
        // Russet & golden-ochre autumn horse-chestnut grove by South Transept & Sacristy (Photo 02):
        (1320, -740, 4),
        (1500, -760, 5),
        (2160, -780, 4),
        (2340, -760, 5),
        (2540, -740, 4),
        (2840, -350, 5),
        // Green chevet & Square Jean-XXIII quay weeping willows (clear of the Memorial prow court):
        (2680, -760, 0),
        (3800, 380, 2),
        (3700, -250, 3),
        (3480, 680, 3),
        // Left Bank Quai de Montebello & Quai de la Tournelle riverside willows & plane trees:
        (-1360, -1880, 2),
        (-1080, -1870, 0),
        (-120, -1840, 3),
        (320, -1830, 2),
        (760, -1820, 1),
        (1240, -1810, 3),
        (1720, -1810, 2),
        (2280, -1810, 0),
        (3560, -1820, 3),
    ];

    let mut out = Vec::with_capacity(sites.len());
    for (idx, &(wx, wy, spec_i)) in sites.iter().enumerate() {
        let col = site_column(wx, wy);
        let rot = rots[idx % 4];
        let (ref prefab, anchor) = specs[spec_i];
        let sz = prefab.size();
        let ra = rot.apply(anchor);
        let mut rmin = [0i32; 3];
        for c0 in [0, sz[0] as i32 - 1] {
            for c1 in [0, sz[1] as i32 - 1] {
                let p = rot.apply([c0, c1, 0]);
                rmin[0] = rmin[0].min(p[0]);
                rmin[1] = rmin[1].min(p[1]);
            }
        }
        let anchor_rot = [ra[0] - rmin[0], ra[1] - rmin[1], anchor[2]];
        let origin = VoxelCoord([
            wx - anchor_rot[0],
            wy - anchor_rot[1],
            col.ground_z - anchor_rot[2],
        ]);
        out.push((Arc::clone(prefab), origin, rot));
    }
    out
}
