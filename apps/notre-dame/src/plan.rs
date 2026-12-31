//! Measured `5 cm` integer bay table, bent choir centerline and West Tower medieval
//! asymmetry constants for Notre-Dame de Paris (`ADR-0132`, `Plan 0177 Phase 2`).
//!
//! Coordinates are expressed in `5 cm` integer voxels (`20` voxels = `1.00 m`):
//! - `+x`: East along the liturgical axis (`WEST_OUTER_X = 0` at the West Front wall plane).
//! - `+y`: North toward the Grand Bras and Right Bank (`-y` South toward the Petit Bras).
//! - `+z`: Up (`z = 0` is the first interior air layer above the paved nave stone floor).

/// Outer stone plane of the main West Front wall (`x = 0`; portal buttresses reach `x = -24`).
pub const WEST_OUTER_X: i32 = 0;
/// Inner West Wall threshold entering the narthex (`2.00 m` wall thickness).
pub const WEST_INNER_X: i32 = 40;
/// Eastern face of the twin-tower West Massif (`Bays 0..=1`, `14.80 m` from outer face).
pub const WEST_MASSIF_END_X: i32 = 296;

/// Western start of the 7-bay Nave flanked by perimeter chapels (`x = 296`).
pub const NAVE_START_X: i32 = 296;
/// Length of each of the 7 Nave bays (`7.00 m` = `140` voxels).
pub const NAVE_BAY_LEN: i32 = 140;
/// Eastern end of the 7-bay Nave / western edge of the Crossing (`x = 1,276`).
pub const NAVE_END_X: i32 = 1276;

/// Western interior edge of the Transept and Crossing (`x = 1,276`).
pub const CROSSING_START_X: i32 = 1276;
/// Liturgical East-West center of the Crossing (`x = 1,416`).
pub const CROSSING_MID_X: i32 = 1416;
/// Eastern interior edge of the Transept and Crossing (`14.00 m` = `280` voxels clear width).
pub const CROSSING_END_X: i32 = 1556;

/// Western start of the 5-bay straight Choir (`x = 1,556`).
pub const CHOIR_START_X: i32 = 1556;
/// Length of each of the 5 straight Choir bays (`5.70 m` = `114` voxels).
pub const CHOIR_BAY_LEN: i32 = 114;
/// Eastern end of the 5-bay straight Choir / chord of the semicircular Apse (`x = 2,126`).
pub const CHOIR_END_X: i32 = 2126;

/// Center `x` of the semicircular Apse, Double Ambulatory and radiating Chevet chapels.
pub const APSE_CX: i32 = 2126;
/// Northward medieval bend of the Choir centerline at the Apse hemicycle (`+1.70 m` = `+34` voxels).
pub const APSE_CY: i32 = 34;
/// Easternmost interior air voxel `+ 1` inside the axial radiating chapel (`x = 2,590`).
pub const APSE_INNER_END_X: i32 = APSE_CX + 464;
/// Outer eastern face of the axial Chevet perimeter wall (`x = 2,614`).
pub const EAST_OUTER_X: i32 = APSE_CX + 488;

/// Total interior clear liturgical length from [`WEST_INNER_X`] (`40`) to [`APSE_INNER_END_X`]
/// (`2,590`): `2,550` voxels = `127.50 m` exact.
pub const INTERIOR_LENGTH_VOXELS: i32 = APSE_INNER_END_X - WEST_INNER_X;
const _: () = assert!(INTERIOR_LENGTH_VOXELS == 2550, "127.50 m at 5 cm/voxel");

/// Exact clear span of the central Nave between main arcade pier inner faces (`12.00 m` = `240` voxels).
pub const NAVE_CLEAR_SPAN: i32 = 240;

// Transverse vessel boundaries in symmetric half-voxel units `a = |2 * (y - centerline_y) + 1|`
// (and radial half-voxel units `two_r` around `(2 * APSE_CX, 2 * APSE_CY - 1)` in the Chevet):
/// Main arcade pier and high clerestory wall inner boundary (`a = 240`, `12.00 m` clear span).
pub const MAIN_ARCADE_A_LO: i32 = 240;
/// Main arcade pier outer boundary (`a = 296`, `28`-voxel = `1.40 m` pier zone, center `268`).
pub const MAIN_ARCADE_A_HI: i32 = 296;
/// Inner aisle (*premier bas-cote*) outer clear boundary (`a = 480`, `92` voxels = `4.60 m` wide).
pub const INNER_AISLE_A_HI: i32 = 480;
/// Intermediate double-aisle pier ring outer boundary (`a = 528`, `24` voxels = `1.20 m`, center `504`).
pub const INTER_ARCADE_A_HI: i32 = 528;
/// Outer aisle (*second bas-cote*) outer clear boundary (`a = 712`, `92` voxels = `4.60 m` wide).
pub const OUTER_AISLE_A_HI: i32 = 712;
/// Chapel threshold arcade wall outer boundary (`a = 752`, `20` voxels = `1.00 m` wall).
pub const CHAPEL_WALL_A_HI: i32 = 752;
/// Side and radiating chapel interior outer boundary (`a = 928`, `88` voxels = `4.40 m` clear depth).
pub const CHAPEL_CLEAR_A_HI: i32 = 928;
/// Outer cathedral perimeter wall outer boundary (`a = 976`, `24` voxels = `1.20 m` thick, `48.80 m` width).
pub const OUTER_WALL_A_HI: i32 = 976;

// Historical West Tower medieval asymmetry (Viollet-le-Duc / Lassus survey: North Tower wider than South):
/// Southern outer face of the South West Tower (`y = -376`, half-open `[-376, -120)`).
pub const SOUTH_TOWER_Y_LO: i32 = -376;
/// Northern inner face (exclusive) of the South West Tower bordering the central nave (`y = -120`).
pub const SOUTH_TOWER_Y_HI: i32 = -120;
/// Width of the South West Tower in `5 cm` voxels (`256` voxels = `12.80 m`).
pub const SOUTH_TOWER_WIDTH: i32 = SOUTH_TOWER_Y_HI - SOUTH_TOWER_Y_LO;

/// Southern inner face (inclusive) of the North West Tower bordering the central nave (`y = +120`).
pub const NORTH_TOWER_Y_LO: i32 = 120;
/// Northern outer face (exclusive) of the North West Tower (`y = +408`, half-open `[120, 408)`).
pub const NORTH_TOWER_Y_HI: i32 = 408;
/// Width of the North West Tower in `5 cm` voxels (`288` voxels = `14.40 m`, `+1.60 m` wider than South).
pub const NORTH_TOWER_WIDTH: i32 = NORTH_TOWER_Y_HI - NORTH_TOWER_Y_LO;
const _: () = assert!(
    NORTH_TOWER_WIDTH > SOUTH_TOWER_WIDTH,
    "historical survey: North Tower is wider than South Tower"
);

/// Center `y` of the South West Portal (*Portal of St. Anne*, aligned with South Inner Aisle).
pub const SOUTH_PORTAL_Y: i32 = -196;
/// Center `y` of the Central West Portal (*Portal of the Last Judgment*, aligned with Nave axis).
pub const CENTRAL_PORTAL_Y: i32 = 0;
/// Center `y` of the North West Portal (*Portal of the Virgin*, aligned with North Inner Aisle).
pub const NORTH_PORTAL_Y: i32 = 198;

/// Transept arm interior North/South clear reach (`|y| < 504`, `50.40 m` interior span).
pub const TRANSEPT_INNER_Y: i32 = 504;
/// Transept North/South Rose facade outer plane (`|y| < 532`, `28` voxels = `1.40 m` wall).
pub const TRANSEPT_OUTER_Y: i32 = 532;

// Vertical masonry elevations in `5 cm` voxels above `z = 0` (nave floor air datum):
/// Springing height of the ground-story pointed main and aisle arcade arches (`8.80 m`).
pub const ARCADE_SPRING_Z: i32 = 176;
/// Pointed crown intrados of the ground-story arcade arches (`11.20 m`).
pub const ARCADE_CROWN_Z: i32 = 224;
/// Top of the ground-story arcade spandrels / vaulted tribune floor datum (`11.80 m`).
pub const GROUND_STORY_TOP_Z: i32 = 236;
/// Springing height of the `37` perimeter and chevet chapel doorways (`3.40 m` >= `50` voxels).
pub const CHAPEL_DOOR_SPRING_Z: i32 = 68;
/// Pointed crown intrados of the `37` chapel doorways (`4.50 m`).
pub const CHAPEL_DOOR_CROWN_Z: i32 = 90;
/// Crown intrados of the central `33.0 m` sexpartite limestone rib vaults (`660` voxels).
pub const VAULT_CROWN_Z: i32 = 660;
/// Walkable floor datum of the open Chimera Gallery linking the West Towers (`46.0 m`).
pub const CHIMERA_GALLERY_Z: i32 = 920;
/// Crown balustrade of the twin `69.0 m` West Towers (`1,380` voxels).
pub const TOWER_TOP_Z: i32 = 1380;
/// Apex of the octagonal corner stair-turret caps (*tourelles*) rising above the West Towers (`71.10 m`).
pub const TOURELLE_TOP_Z: i32 = 1422;
/// Apex of Viollet-le-Duc's 1859 crossing *fleche* gilded rooster (`96.0 m`).
pub const FLECHE_TOP_Z: i32 = 1920;

/// Conservative 3D bounding box `[min, max]` (inclusive) enclosing all cathedral masonry,
/// south-choir Neo-Gothic Sacristy (`y >= -860`), `40`-voxel buttress gargoyles, pitched lead
/// roof and `96 m` crossing *fleche*.
pub const CATHEDRAL_MIN: [i32; 3] = [-32, -880, -24];
pub const CATHEDRAL_MAX: [i32; 3] = [2688, 596, 1940];

/// Architectural zone of a longitudinal bay in [`BAYS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BayZone {
    WestMassif,
    Nave,
    Crossing,
    Choir,
    Apse,
}

/// Measured longitudinal bay entry in `5 cm` integer voxel coordinates (`Plan 0177`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaySpec {
    pub index: usize,
    pub zone: BayZone,
    pub x_lo: i32,
    pub x_hi: i32,
    /// Medieval northward choir centerline offset in `5 cm` voxels at the bay midpoint.
    pub axis_y_offset: i32,
    /// High sexpartite vault crown elevation above the `z = 0` nave floor (`660` = `33.0 m`).
    pub vault_crown_z: i32,
    /// Whether two-tier `15 m`-span flying buttresses brace this bay's exterior.
    pub has_flyer: bool,
}

/// Complete measured longitudinal bay table from West Front (`x = 40`) to Chevet (`x = 2,590`).
pub const BAYS: [BaySpec; 16] = [
    BaySpec {
        index: 0,
        zone: BayZone::WestMassif,
        x_lo: 40,
        x_hi: 156,
        axis_y_offset: 0,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: false,
    },
    BaySpec {
        index: 1,
        zone: BayZone::WestMassif,
        x_lo: 156,
        x_hi: 296,
        axis_y_offset: 0,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: false,
    },
    BaySpec {
        index: 2,
        zone: BayZone::Nave,
        x_lo: 296,
        x_hi: 436,
        axis_y_offset: 0,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: true,
    },
    BaySpec {
        index: 3,
        zone: BayZone::Nave,
        x_lo: 436,
        x_hi: 576,
        axis_y_offset: 0,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: true,
    },
    BaySpec {
        index: 4,
        zone: BayZone::Nave,
        x_lo: 576,
        x_hi: 716,
        axis_y_offset: 0,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: true,
    },
    BaySpec {
        index: 5,
        zone: BayZone::Nave,
        x_lo: 716,
        x_hi: 856,
        axis_y_offset: 0,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: true,
    },
    BaySpec {
        index: 6,
        zone: BayZone::Nave,
        x_lo: 856,
        x_hi: 996,
        axis_y_offset: 0,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: true,
    },
    BaySpec {
        index: 7,
        zone: BayZone::Nave,
        x_lo: 996,
        x_hi: 1136,
        axis_y_offset: 0,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: true,
    },
    BaySpec {
        index: 8,
        zone: BayZone::Nave,
        x_lo: 1136,
        x_hi: 1276,
        axis_y_offset: 0,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: true,
    },
    BaySpec {
        index: 9,
        zone: BayZone::Crossing,
        x_lo: 1276,
        x_hi: 1556,
        axis_y_offset: 0,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: false,
    },
    BaySpec {
        index: 10,
        zone: BayZone::Choir,
        x_lo: 1556,
        x_hi: 1670,
        axis_y_offset: 3,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: true,
    },
    BaySpec {
        index: 11,
        zone: BayZone::Choir,
        x_lo: 1670,
        x_hi: 1784,
        axis_y_offset: 10,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: true,
    },
    BaySpec {
        index: 12,
        zone: BayZone::Choir,
        x_lo: 1784,
        x_hi: 1898,
        axis_y_offset: 17,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: true,
    },
    BaySpec {
        index: 13,
        zone: BayZone::Choir,
        x_lo: 1898,
        x_hi: 2012,
        axis_y_offset: 24,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: true,
    },
    BaySpec {
        index: 14,
        zone: BayZone::Choir,
        x_lo: 2012,
        x_hi: 2126,
        axis_y_offset: 31,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: true,
    },
    BaySpec {
        index: 15,
        zone: BayZone::Apse,
        x_lo: 2126,
        x_hi: 2590,
        axis_y_offset: 34,
        vault_crown_z: VAULT_CROWN_Z,
        has_flyer: true,
    },
];

/// Longitudinal `x` coordinates of the main and double-aisle pier stations across the
/// West Massif, Nave, Crossing and straight Choir (`15` stations).
pub const PIER_XS: [i32; 15] = [
    156, 296, 436, 576, 716, 856, 996, 1136, 1276, 1556, 1670, 1784, 1898, 2012, 2126,
];

/// Smooth integer medieval centerline `y` offset at longitudinal coordinate `x`:
/// `0` across West Massif, Nave and Crossing (`x <= 1,556`), bending northward (`+y`)
/// smoothly across the Choir to `+34` voxels (`+1.70 m`) at the Apse (`x >= 2,126`).
#[inline]
pub const fn centerline_y(x: i32) -> i32 {
    if x <= CHOIR_START_X {
        0
    } else if x >= CHOIR_END_X {
        APSE_CY
    } else {
        ((x - CHOIR_START_X) * APSE_CY + 285) / (CHOIR_END_X - CHOIR_START_X)
    }
}

/// Signed transverse distance from the bent liturgical centerline in half-voxel units:
/// `|two_dy| < 240` spans exactly `240` integer voxels (`dy in -120..=119` = `12.00 m`).
#[inline]
pub const fn two_dy(x: i32, y: i32) -> i32 {
    2 * (y - centerline_y(x)) + 1
}

/// Radial distance in half-voxel units from the semicircular Apse center `(APSE_CX, APSE_CY - 0.5)`,
/// matching [`two_dy`] identically along the chord `x = APSE_CX`.
#[inline]
pub fn apse_two_r(x: i32, y: i32) -> i32 {
    let tdx = i64::from(x) * 2 - i64::from(APSE_CX) * 2;
    let tdy = i64::from(y) * 2 - (i64::from(APSE_CY) * 2 - 1);
    let r2 = (tdx * tdx + tdy * tdy) as u64;
    r2.isqrt() as i32
}

/// Looks up the [`BaySpec`] containing longitudinal coordinate `x`, if `x` lies within `[40, 2,590)`.
#[inline]
pub fn bay_at_x(x: i32) -> Option<BaySpec> {
    if !(WEST_INNER_X..APSE_INNER_END_X).contains(&x) {
        return None;
    }
    BAYS.into_iter().find(|b| x >= b.x_lo && x < b.x_hi)
}
