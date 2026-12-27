//! Pre-April-2019 *"La Foret"* 13th-century oak roof carpentry and longitudinal inspection
//! catwalk above the `33.0 m` (`z = 660`) limestone vault extrados (`ADR-0132`, `Plan 0178 Phase 1`).
//!
//! All geometry evaluates in pure `5 cm` integers (`20` voxels = `1.00 m`, zero floating point):
//! - Primary trusses (*fermes principales*) every `85` voxels (`4.25 m`, `20–30 cm` = `4–6`-voxel
//!   heartwood oak tie-beams, king-posts, principal rafters, double collar beams, queen-posts
//!   and diagonal struts).
//! - Secondary trusses (*fermes secondaires*) every `17` voxels (`0.85 m`, `10–15 cm` = `2–3`-voxel
//!   common rafters, collar beams, sole pieces and upper king-pendants).
//! - Longitudinal ridge beam (*faitage*), twin purlin tiers, double wall plates (*sablieres*),
//!   central and lateral Saint-Andrew wind braces (*croix de Saint-Andre*), and a continuous
//!   walkable oak catwalk with handrails (`z = 686` deck) running from the West Organ Bay
//!   through the Nave, Crossing and bent Choir.

use crate::Rows;
use crate::plan::{
    APSE_CX, APSE_CY, CHOIR_END_X, CROSSING_END_X, CROSSING_MID_X, CROSSING_START_X,
    TRANSEPT_INNER_Y,
};
use crate::roof::in_dormer_aperture;
use svet_world::MaterialId;

/// Wall-plate elevation resting directly atop the high clerestory walls (`33.80 m`),
/// clearing the highest curved limestone vault extrados crown (`z = 675`).
pub const WALL_PLATE_Z: i32 = 676;
/// Half-span of the Nave, Choir and Apse pitched roof from ridge to outer wall-plate edge
/// (`6.65 m` = `133` voxels; `133 * 10 / 7 = 190` exact).
pub const ROOF_HALF_SPAN: i32 = 133;
/// Exact ridge elevation (`43.30 m` = `866` voxels; slope `190 / 133 = 10 / 7`, `55.01 deg`).
pub const ROOF_RIDGE_Z: i32 = WALL_PLATE_Z + 190;
/// Half-span of the North and South Transept roof arms (`7.40 m` = `148` voxels), meeting
/// the Nave/Choir ridge cleanly at [`ROOF_RIDGE_Z`].
pub const TRANSEPT_HALF_SPAN: i32 = 148;

/// Spacing between primary trusses (*fermes principales*) in `5 cm` voxels (`4.25 m`).
pub const PRIMARY_SPACING: i32 = 85;
/// Spacing between secondary trusses (*fermes secondaires*) in `5 cm` voxels (`0.85 m`).
pub const SECONDARY_SPACING: i32 = 17;
const _: () = assert!(
    PRIMARY_SPACING == SECONDARY_SPACING * 5,
    "every 5th truss station is a primary truss"
);

/// Western longitudinal start of the pitched attic carpentry behind the West Towers (`x = 164`).
pub const ATTIC_X_START: i32 = 164;
/// Eastern longitudinal end of the straight Choir trusses at the Apse chord (`x = 2,126`).
pub const ATTIC_X_END: i32 = CHOIR_END_X;
/// First primary truss station along the Nave/Choir (`x = 180`).
pub const TRUSS_X0: i32 = 180;
/// First primary truss station along the North/South Transept arms (`|y| = 180`).
pub const TRANSEPT_TRUSS_Y0: i32 = 180;

/// Walkable top surface of the longitudinal oak inspection catwalk (`34.30 m`).
pub const CATWALK_DECK_Z: i32 = 686;
/// Transverse offset of the catwalk centerline north of the central king-post (`+1.10 m`).
pub const CATWALK_DY_CENTER: i32 = 22;
/// Half-width of the walkable clear catwalk deck between handrails (`14` voxels = `0.70 m`,
/// `1.45 m` total clear width).
pub const CATWALK_HALF_W: i32 = 14;
/// Western start of the walkable inspection catwalk (`x = 176`).
pub const CATWALK_X_START: i32 = 176;
/// Eastern end of the walkable inspection catwalk in the Choir (`x = 2,110`).
pub const CATWALK_X_END: i32 = 2110;

/// Elevation of the lower collar beam soffit (`37.60 m`, giving `3.30 m` = `66` voxels of
/// clear headroom above [`CATWALK_DECK_Z`]).
pub const LOWER_COLLAR_Z: i32 = 752;
/// Elevation of the upper collar beam soffit (`40.30 m`).
pub const UPPER_COLLAR_Z: i32 = 806;

/// Measured integer specification of one transverse oak roof truss in *"La Foret"*.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrussFrame {
    pub x_center: i32,
    pub half_span: i32,
    pub wall_plate_z: i32,
    pub ridge_z: i32,
    pub primary: bool,
}

/// Inner pitched `55 deg` (`10 / 7`) roof slope elevation at transverse half-distance `v >= 0`
/// from the Nave, Choir or Apse ridge (`v = 0 -> 866`, `v = 133 -> 676`).
#[inline]
pub const fn roof_slope_z(v: i32) -> i32 {
    let vc = if v < 0 {
        0
    } else if v > ROOF_HALF_SPAN {
        ROOF_HALF_SPAN
    } else {
        v
    };
    WALL_PLATE_Z + ((ROOF_HALF_SPAN - vc) * 10) / 7
}

/// Inner pitched roof slope elevation along the North and South Transept arms at distance
/// `ux = |x - CROSSING_MID_X|` (`ux = 0 -> 866`, `ux = 148 -> 676`).
#[inline]
pub const fn transept_slope_z(ux: i32) -> i32 {
    let vc = if ux < 0 {
        0
    } else if ux > TRANSEPT_HALF_SPAN {
        TRANSEPT_HALF_SPAN
    } else {
        ux
    };
    ROOF_RIDGE_Z - (vc * 190) / TRANSEPT_HALF_SPAN
}

/// Returns the nearest Nave/Choir [`TrussFrame`] if `x` falls on a truss station outside the
/// open Crossing square (`[CROSSING_START_X, CROSSING_END_X)`).
#[inline]
pub fn truss_at_x(x: i32) -> Option<TrussFrame> {
    if !(ATTIC_X_START..ATTIC_X_END).contains(&x) || (CROSSING_START_X..CROSSING_END_X).contains(&x)
    {
        return None;
    }
    let rel = x - TRUSS_X0;
    let q = (rel + SECONDARY_SPACING / 2).div_euclid(SECONDARY_SPACING);
    let x_center = TRUSS_X0 + q * SECONDARY_SPACING;
    if !(ATTIC_X_START..ATTIC_X_END).contains(&x_center)
        || (CROSSING_START_X..CROSSING_END_X).contains(&x_center)
    {
        return None;
    }
    let primary = q.rem_euclid(5) == 0;
    Some(TrussFrame {
        x_center,
        half_span: ROOF_HALF_SPAN,
        wall_plate_z: WALL_PLATE_Z,
        ridge_z: ROOF_RIDGE_Z,
        primary,
    })
}

/// Lists every Nave and straight Choir [`TrussFrame`] from west to east.
pub fn nave_and_choir_trusses() -> Vec<TrussFrame> {
    let mut out = Vec::new();
    let mut x = TRUSS_X0;
    while x < ATTIC_X_END {
        if !(CROSSING_START_X..CROSSING_END_X).contains(&x) {
            let primary = (x - TRUSS_X0).rem_euclid(PRIMARY_SPACING) == 0;
            out.push(TrussFrame {
                x_center: x,
                half_span: ROOF_HALF_SPAN,
                wall_plate_z: WALL_PLATE_Z,
                ridge_z: ROOF_RIDGE_Z,
                primary,
            });
        }
        x += SECONDARY_SPACING;
    }
    out
}

/// Seven Q14 unit vectors `(cos, sin)` matching the semicircular Apse hemicycle for radial
/// oak half-trusses in the eastern *croupe de l'abside*.
const APSE_TRUSS_RAYS_Q14: [[i32; 2]; 7] = [
    [2565, -16182],
    [8192, -14189],
    [13114, -9828],
    [16384, 0],
    [13114, 9828],
    [8192, 14189],
    [2565, 16182],
];

/// Evaluates whether `(u, z)` lies within `half_w` of the line segment `(u0, z0) -> (u1, z1)`.
#[inline]
fn on_strut(u: i32, z: i32, u0: i32, z0: i32, u1: i32, z1: i32, half_w: i32) -> bool {
    let min_u = u0.min(u1) - half_w;
    let max_u = u0.max(u1) + half_w;
    let min_z = z0.min(z1) - half_w;
    let max_z = z0.max(z1) + half_w;
    if u < min_u || u > max_u || z < min_z || z > max_z {
        return false;
    }
    let du = i64::from(u1 - u0);
    let dz = i64::from(z1 - z0);
    let len = ((du * du + dz * dz) as u64).isqrt().max(1) as i64;
    let cross = (i64::from(u - u0) * dz - i64::from(z - z0) * du).abs();
    cross <= i64::from(half_w) * len
}

/// Evaluates the walkable longitudinal oak inspection catwalk and handrails (`x in [176, 2110)`).
#[inline]
fn catwalk_at(x: i32, dy: i32, z: i32, rows: &Rows) -> Option<MaterialId> {
    if !(CATWALK_X_START..CATWALK_X_END).contains(&x) || !(681..706).contains(&z) {
        return None;
    }
    let dy_cat = dy - CATWALK_DY_CENTER;
    // Longitudinal oak stringers (`z in [681, 684)`) carrying the catwalk planks across bays:
    if (681..684).contains(&z) && ((-12..-9).contains(&dy_cat) || (10..13).contains(&dy_cat)) {
        return Some(rows.oak_beam);
    }
    // Walkable `2`-voxel (`10 cm`) oak deck planks (`z in [684, 686)` -> stand at `z = 686`):
    if (684..CATWALK_DECK_Z).contains(&z) && dy_cat.abs() <= CATWALK_HALF_W {
        return Some(rows.oak_plank);
    }
    // South (`dy_cat in [-16, -15]`) and North (`dy_cat in [15, 16]`) oak handrails + balusters:
    if (CATWALK_DECK_Z..706).contains(&z) && (15..=16).contains(&dy_cat.abs()) {
        let on_top_rail = z >= 704;
        let on_mid_rail = (695..697).contains(&z);
        let on_post = x.rem_euclid(28) < 2;
        if on_top_rail || on_mid_rail || on_post {
            return Some(rows.oak_plank);
        }
    }
    None
}

#[derive(Clone, Copy)]
struct TrussSample {
    dx: i32,
    dy: i32,
    v: i32,
    half_span: i32,
    z: i32,
    z_slope: i32,
    primary: bool,
    catwalk_clear: bool,
}

/// Evaluates a single primary or secondary oak truss cross-section at local coordinates
/// `(dx, v, z, z_slope)` where `dx` is signed offset from truss plane and `v >= 0` is
/// distance from the ridge centerline (`half_span` = `133` for Nave/Choir, `148` for Transept).
#[inline]
fn truss_profile_at(s: TrussSample, rows: &Rows) -> Option<MaterialId> {
    let TrussSample {
        dx,
        dy,
        v,
        half_span,
        z,
        z_slope,
        primary,
        catwalk_clear,
    } = s;
    if primary {
        // 1. Massive primary tie-beam (*entrait*): `6` voxels (`30 cm`) wide x `6` voxels tall
        // (`z in [678, 684)`), spanning between north & south wall plates cleanly above vault crown (`675`).
        if (-3..=2).contains(&dx) && (678..684).contains(&z) && v <= half_span - 2 {
            return Some(rows.oak_beam);
        }
        // 2. Principal rafters (*arbaletriers*): `5` voxels (`25 cm`) wide along the `55 deg` slope.
        if (-2..=2).contains(&dx) && z >= z_slope - 7 && z <= z_slope - 2 && v <= half_span {
            return Some(rows.oak_beam);
        }
        // 3. Central king-post (*poincon*): `4 x 4` voxels (`20 x 20 cm`) from tie-beam to ridge.
        if (-2..=1).contains(&dx) && (-2..=1).contains(&dy) && (684..ROOF_RIDGE_Z - 4).contains(&z)
        {
            return Some(rows.oak_beam);
        }
        // 4. Lower & upper collar beams (*faux-entraits*): `4` voxels wide, `5`/`4` voxels tall.
        if (-2..=1).contains(&dx) {
            if (LOWER_COLLAR_Z..LOWER_COLLAR_Z + 5).contains(&z) && z <= z_slope - 3 {
                return Some(rows.oak_beam);
            }
            if (UPPER_COLLAR_Z..UPPER_COLLAR_Z + 4).contains(&z) && z <= z_slope - 3 {
                return Some(rows.oak_timber);
            }
            // Twin intermediate queen-posts (*potelets*) outside the catwalk corridor (`v in [62, 66)`).
            if (62..66).contains(&v) && z >= 684 && z <= z_slope - 4 {
                return Some(rows.oak_beam);
            }
            // Upper diagonal struts (*contrefiches*) from king-post (`z = 757`) to rafters (`v = 42, z = 805`).
            if (LOWER_COLLAR_Z + 5..=UPPER_COLLAR_Z + 2).contains(&z)
                && on_strut(v, z, 2, LOWER_COLLAR_Z + 5, 42, UPPER_COLLAR_Z, 2)
            {
                return Some(rows.oak_timber);
            }
            // Lower outer knee-braces (*aisseliers*) from queen-post to eaves rafters (`v in [66, 98]`).
            if (684..=748).contains(&z) && v >= 64 && on_strut(v, z, 65, 704, 96, 728, 2) {
                return Some(rows.oak_timber);
            }
            // Inner diagonal braces from queen-post (`v = 62, z = 720`) to lower collar (`v = 44, z = 752`),
            // staying strictly outside the catwalk corridor (`catwalk_clear` guards `v < 42`).
            if !catwalk_clear
                && (720..=LOWER_COLLAR_Z).contains(&z)
                && v >= 42
                && on_strut(v, z, 62, 720, 44, LOWER_COLLAR_Z, 2)
            {
                return Some(rows.oak_timber);
            }
        }
        return None;
    }

    // Secondary truss (*ferme secondaire*, every `0.85 m`): `3`-voxel (`15 cm`) oak timbers.
    if (-1..=1).contains(&dx) {
        // Common rafters (*chevrons*) following the `55 deg` roof pitch.
        if z >= z_slope - 5 && z <= z_slope - 2 && v <= half_span {
            return Some(rows.oak_timber);
        }
        // Secondary lower and upper collar beams.
        if ((LOWER_COLLAR_Z..LOWER_COLLAR_Z + 3).contains(&z)
            || (UPPER_COLLAR_Z..UPPER_COLLAR_Z + 3).contains(&z))
            && z <= z_slope - 3
        {
            return Some(rows.oak_timber);
        }
        // Upper secondary king-pendant from lower collar beam to ridge (`3 x 3` voxels).
        if (-1..=1).contains(&dy) && (LOWER_COLLAR_Z + 3..ROOF_RIDGE_Z - 4).contains(&z) {
            return Some(rows.oak_timber);
        }
        // Eaves sole pieces (*blochets*) and ashlar struts (*jambettes*) framing the vault haunches.
        if (678..681).contains(&z) && v >= half_span - 28 && v <= half_span - 2 {
            return Some(rows.oak_timber);
        }
        if (half_span - 28..half_span - 25).contains(&v) && z >= 681 && z <= z_slope - 3 {
            return Some(rows.oak_timber);
        }
    }
    None
}

/// Evaluates longitudinal Nave/Choir beams (ridge beam, purlins, double wall plates, and
/// central + lateral Saint-Andrew wind braces) between primary trusses.
#[inline]
fn longitudinal_nave_members_at(
    x: i32,
    dy: i32,
    v: i32,
    z: i32,
    z_slope: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    // 1. Double oak wall plates (*sablieres*) sitting atop the clerestory walls (`z in [676, 681)`).
    if (WALL_PLATE_Z..WALL_PLATE_Z + 5).contains(&z)
        && ((120..124).contains(&v) || (127..131).contains(&v))
    {
        return Some(rows.oak_beam);
    }
    // 2. Longitudinal ridge beam (*faitage*) beneath the roof apex (`z in [854, 859)`).
    if (-2..=1).contains(&dy) && (ROOF_RIDGE_Z - 12..ROOF_RIDGE_Z - 7).contains(&z) {
        return Some(rows.oak_beam);
    }
    // 3. Two longitudinal purlin tiers (*pannes*) on both north and south slopes.
    if ((42..46).contains(&v) && (794..799).contains(&z))
        || ((84..88).contains(&v) && (734..739).contains(&z))
    {
        return Some(rows.oak_timber);
    }
    // 4. Longitudinal Saint-Andrew wind braces (*croix de Saint-Andre*) spanning between primary
    // trusses (`PRIMARY_SPACING = 85`):
    let lx = (x - TRUSS_X0).rem_euclid(PRIMARY_SPACING);
    // Central upper spine X-braces (`dy in [-1, 1]`, `z in [757, 854)` above lower collar):
    if (-1..=1).contains(&dy)
        && (LOWER_COLLAR_Z + 5..ROOF_RIDGE_Z - 12).contains(&z)
        && (on_strut(
            lx,
            z,
            0,
            LOWER_COLLAR_Z + 5,
            PRIMARY_SPACING,
            ROOF_RIDGE_Z - 12,
            2,
        ) || on_strut(
            lx,
            z,
            0,
            ROOF_RIDGE_Z - 12,
            PRIMARY_SPACING,
            LOWER_COLLAR_Z + 5,
            2,
        ))
    {
        return Some(rows.oak_timber);
    }
    // Flanking queen-post bay X-braces (`v in [63, 65]`, `z in [684, 752)` flanking the catwalk):
    if (63..=65).contains(&v)
        && (684..LOWER_COLLAR_Z).contains(&z)
        && z <= z_slope - 4
        && (on_strut(lx, z, 0, 684, PRIMARY_SPACING, LOWER_COLLAR_Z, 2)
            || on_strut(lx, z, 0, LOWER_COLLAR_Z, PRIMARY_SPACING, 684, 2))
    {
        return Some(rows.oak_timber);
    }
    None
}

/// Evaluates the Crossing oak base ring (`x in [1,276, 1,556)`, `|y| < 133`) connecting Nave,
/// Choir and Transept carpentry while keeping the longitudinal catwalk corridor open.
#[inline]
fn crossing_carpentry_at(x: i32, y: i32, z: i32, rows: &Rows) -> Option<MaterialId> {
    let ux = (x - CROSSING_MID_X).abs();
    let ay = y.abs();
    let z_roof = roof_slope_z(ay).max(transept_slope_z(ux));
    if z >= z_roof - 1 {
        return None;
    }

    // Perimeter tie-beams at the four crossing sides (`z in [678, 684)`, flush under catwalk):
    if (678..684).contains(&z)
        && (((128..=136).contains(&ux) && ay <= 132) || ((120..=128).contains(&ay) && ux <= 140))
    {
        return Some(rows.oak_beam);
    }
    // Four massive corner oak crossing posts (`6 x 6` voxels = `30 x 30 cm`) over the crossing piers:
    if (114..=120).contains(&ux) && (110..=116).contains(&ay) && z >= WALL_PLATE_Z && z < z_roof - 2
    {
        return Some(rows.oak_beam);
    }
    // Elevated crossing collar square (`z in [752, 758)`, safely above catwalk headroom)
    // and ridge/hip valley rafters converging toward the crossing apex (`1416, 0, 866`):
    if (LOWER_COLLAR_Z..LOWER_COLLAR_Z + 6).contains(&z)
        && (((52..=58).contains(&ux) && ay <= 58)
            || ((52..=58).contains(&ay) && ux <= 58)
            || ((ux - ay).abs() <= 4 && ux <= 118))
    {
        return Some(rows.oak_beam);
    }
    // Four diagonal valley rafters (`z in [z_roof - 7, z_roof - 2]`) meeting at the crossing ridge:
    if (ux * 133 - ay * 148).abs() <= 4 * 148 && z >= z_roof - 7 && z <= z_roof - 2 {
        return Some(rows.oak_beam);
    }
    // Crossing upper timber struts above `LOWER_COLLAR_Z + 6` framing the crossing stool:
    if z >= LOWER_COLLAR_Z + 6
        && z < z_roof - 2
        && (((52..=57).contains(&ux) && (52..=57).contains(&ay))
            || ((ux <= 3 || ay <= 3)
                && ux.max(ay) <= 56
                && (UPPER_COLLAR_Z..UPPER_COLLAR_Z + 5).contains(&z)))
    {
        return Some(rows.oak_timber);
    }
    None
}

/// Evaluates North and South Transept arm oak trusses (`x in [1,276, 1,556)`, `|y| in [133, 504)`).
#[inline]
fn transept_carpentry_at(x: i32, y: i32, z: i32, rows: &Rows) -> Option<MaterialId> {
    let ay = y.abs();
    if !(ROOF_HALF_SPAN..TRANSEPT_INNER_Y).contains(&ay) {
        return None;
    }
    let ux_signed = x - CROSSING_MID_X;
    let ux = ux_signed.abs();
    if ux > TRANSEPT_HALF_SPAN {
        return None;
    }
    let z_slope = transept_slope_z(ux);
    if z >= z_slope - 1 {
        return None;
    }

    // Wall plates along east/west transept clerestory walls (`ux in [138, 146)`):
    if (WALL_PLATE_Z..WALL_PLATE_Z + 5).contains(&z)
        && ((138..142).contains(&ux) || (144..148).contains(&ux))
    {
        return Some(rows.oak_beam);
    }
    // Transept ridge beam & purlins:
    if (-2..=1).contains(&ux_signed) && (ROOF_RIDGE_Z - 12..ROOF_RIDGE_Z - 7).contains(&z) {
        return Some(rows.oak_beam);
    }
    if ((46..50).contains(&ux) && (796..801).contains(&z))
        || ((92..96).contains(&ux) && (736..741).contains(&z))
    {
        return Some(rows.oak_timber);
    }
    // Longitudinal Saint-Andrew wind braces along transept spine:
    let ly = (ay - TRANSEPT_TRUSS_Y0).rem_euclid(PRIMARY_SPACING);
    if (-1..=1).contains(&ux_signed)
        && (LOWER_COLLAR_Z + 5..ROOF_RIDGE_Z - 12).contains(&z)
        && (on_strut(
            ly,
            z,
            0,
            LOWER_COLLAR_Z + 5,
            PRIMARY_SPACING,
            ROOF_RIDGE_Z - 12,
            2,
        ) || on_strut(
            ly,
            z,
            0,
            ROOF_RIDGE_Z - 12,
            PRIMARY_SPACING,
            LOWER_COLLAR_Z + 5,
            2,
        ))
    {
        return Some(rows.oak_timber);
    }

    // Transverse primary (`85`) and secondary (`17`) transept trusses along `y`:
    let rel = ay - TRANSEPT_TRUSS_Y0;
    let q = (rel + SECONDARY_SPACING / 2).div_euclid(SECONDARY_SPACING);
    let y_center = TRANSEPT_TRUSS_Y0 + q * SECONDARY_SPACING;
    if !(ROOF_HALF_SPAN + 4..TRANSEPT_INNER_Y - 4).contains(&y_center) {
        return None;
    }
    let dy_tr = ay - y_center;
    if dy_tr.abs() > 3 {
        return None;
    }
    let primary = q.rem_euclid(5) == 0;
    truss_profile_at(
        TrussSample {
            dx: dy_tr,
            dy: ux_signed,
            v: ux,
            half_span: TRANSEPT_HALF_SPAN,
            z,
            z_slope,
            primary,
            catwalk_clear: false,
        },
        rows,
    )
}

/// Evaluates the radial oak half-trusses (*croupe de l'abside*) over the semicircular Apse
/// hemicycle (`x >= APSE_CX`, `two_r / 2 <= ROOF_HALF_SPAN`).
#[inline]
fn apse_carpentry_at(x: i32, y: i32, two_r: i32, z: i32, rows: &Rows) -> Option<MaterialId> {
    let r = two_r / 2;
    if x < APSE_CX || r > ROOF_HALF_SPAN {
        return None;
    }
    let z_slope = roof_slope_z(r);
    if z >= z_slope - 1 {
        return None;
    }

    // Semicircular wall plates and purlin rings:
    if (WALL_PLATE_Z..WALL_PLATE_Z + 5).contains(&z)
        && ((120..124).contains(&r) || (127..131).contains(&r))
    {
        return Some(rows.oak_beam);
    }
    if ((42..46).contains(&r) && (794..799).contains(&z))
        || ((84..88).contains(&r) && (734..739).contains(&z))
    {
        return Some(rows.oak_timber);
    }
    // Central Apse king-post at `(APSE_CX, APSE_CY)`:
    if (x - APSE_CX).abs() <= 2 && (y - APSE_CY).abs() <= 2 && (678..ROOF_RIDGE_Z - 4).contains(&z)
    {
        return Some(rows.oak_beam);
    }

    // Seven radiating oak half-trusses fanning out from the Apse king-post to the hemicycle wall:
    let dx = x - APSE_CX;
    let dy = y - APSE_CY;
    for [ux_q, uy_q] in APSE_TRUSS_RAYS_Q14 {
        let along = (i64::from(dx) * i64::from(ux_q) + i64::from(dy) * i64::from(uy_q)) >> 14;
        if along < 0 {
            continue;
        }
        let perp = ((i64::from(dx) * i64::from(-uy_q) + i64::from(dy) * i64::from(ux_q)).abs()
            >> 14) as i32;
        if perp <= 2 {
            if (678..684).contains(&z) && r <= ROOF_HALF_SPAN - 2 {
                return Some(rows.oak_beam);
            }
            if z >= z_slope - 6 && z <= z_slope - 2 {
                return Some(rows.oak_beam);
            }
            if ((LOWER_COLLAR_Z..LOWER_COLLAR_Z + 4).contains(&z)
                || (UPPER_COLLAR_Z..UPPER_COLLAR_Z + 4).contains(&z))
                && z <= z_slope - 3
            {
                return Some(rows.oak_timber);
            }
            if (62..66).contains(&r) && z >= 684 && z <= z_slope - 4 {
                return Some(rows.oak_timber);
            }
        }
    }
    None
}

/// Evaluates all *"La Foret"* 13th-century oak carpentry and inspection catwalk voxels at
/// `(x, y, z)` (`pad == 0` exact `5 cm` voxels only; interior timbers are enclosed by the
/// exterior lead roof at coarse clip levels `1..3`).
pub fn carpentry_at(
    x: i32,
    y: i32,
    tdy: i32,
    two_r: i32,
    z: i32,
    pad: i32,
    rows: &Rows,
) -> Option<MaterialId> {
    if pad > 0 || !(WALL_PLATE_Z..ROOF_RIDGE_Z).contains(&z) {
        return None;
    }

    let dy = (tdy - 1) / 2;
    let v = tdy.abs() / 2;

    // 1. Longitudinal inspection catwalk (`x in [176, 2110)`), spanning Nave, Crossing & Choir.
    if let Some(m) = catwalk_at(x, dy, z, rows) {
        return Some(m);
    }

    // 2. Crossing oak base framing and North/South Transept oak trusses (`x in [1,276, 1,556)`).
    if (CROSSING_START_X - 8..CROSSING_END_X + 8).contains(&x) && y.abs() < TRANSEPT_INNER_Y {
        if y.abs() < ROOF_HALF_SPAN {
            if (CROSSING_START_X..CROSSING_END_X).contains(&x) {
                return crossing_carpentry_at(x, y, z, rows);
            }
        } else {
            return transept_carpentry_at(x, y, z, rows);
        }
    }

    // 3. Straight Nave & Choir *"La Foret"* primary and secondary oak trusses (`x in [164, 2,126)`).
    if (ATTIC_X_START..ATTIC_X_END).contains(&x)
        && !(CROSSING_START_X..CROSSING_END_X).contains(&x)
        && v <= ROOF_HALF_SPAN
    {
        let z_slope = roof_slope_z(v);
        if z >= z_slope - 1 {
            return None;
        }
        // Step rafters and purlins aside inside dormer lucarne daylight apertures:
        if in_dormer_aperture(x, v, z) {
            return None;
        }
        if let Some(truss) = truss_at_x(x) {
            let dx = x - truss.x_center;
            if dx.abs() <= 3 {
                let in_catwalk_band =
                    (dy - CATWALK_DY_CENTER).abs() <= CATWALK_HALF_W + 3 && z >= CATWALK_DECK_Z;
                if let Some(m) = truss_profile_at(
                    TrussSample {
                        dx,
                        dy,
                        v,
                        half_span: truss.half_span,
                        z,
                        z_slope,
                        primary: truss.primary,
                        catwalk_clear: in_catwalk_band,
                    },
                    rows,
                ) {
                    return Some(m);
                }
            }
        }
        return longitudinal_nave_members_at(x, dy, v, z, z_slope, rows);
    }

    // 4. Semicircular Apse radial oak half-trusses (`x >= APSE_CX`).
    if x >= APSE_CX {
        return apse_carpentry_at(x, y, two_r, z, rows);
    }

    None
}
