//! Viollet-le-Duc's 1859 `96.0 m` (`z = 1,920`) crossing *fleche* over Notre-Dame de Paris:
//! radial oak crossing stool framing, sloped lead-clad pedestal with four diagonal apostle
//! ridges, two open-work octagonal Gothic lantern tiers with pointed lancets, gables and
//! pinnacles, tapered crocketed needle spire, finial cross and gilded copper rooster
//! (*coq dore*), plus analytical `coarse_chunk` spire preservation across clip levels `1..3`
//! (`ADR-0132`, `Plan 0178 Phase 3`).

use std::sync::Arc;

use crate::Rows;
use crate::carpentry::{
    CATWALK_DECK_Z, CATWALK_DY_CENTER, CATWALK_HALF_W, LOWER_COLLAR_Z, ROOF_RIDGE_Z, WALL_PLATE_Z,
    roof_slope_z, transept_slope_z,
};
use crate::plan::CROSSING_MID_X;
use crate::sculptures::{PrefabLibrary, rot_90, rot_180, rot_270};
use svet_world::{MaterialId, Prefab, Rot, VoxelCoord};

/// Exact apex elevation of the gilded copper rooster atop the 1859 *fleche* (`96.00 m`).
pub const FLECHE_TOP_Z: i32 = 1920;
/// Base elevation where the octagonal lead-clad pedestal emerges above the crossing roof (`43.30 m`).
pub const FLECHE_BASE_Z: i32 = ROOF_RIDGE_Z;
/// Conservative outer half-extent in `x`/`y` enclosing the crossing stool and apostle ridges.
pub const FLECHE_MAX_HALF_EXTENT: i32 = 84;

/// Integer octagonal apothem distance `max(|dx|, |dy|, (|dx| + |dy|) * 181 >> 8)`.
#[inline]
pub const fn oct_dist(ax: i32, ay: i32) -> i32 {
    let m = if ax > ay { ax } else { ay };
    let d = ((ax + ay) * 181) >> 8;
    if d > m { d } else { m }
}

/// Evaluates whether `(ax, ay)` lies along one of the 8 octagonal corner ribs (`tan 22.5 deg ~ 53/128`).
#[inline]
const fn on_oct_rib(ax: i32, ay: i32, half_w: i32) -> bool {
    let hi = if ax > ay { ax } else { ay };
    let lo = if ax < ay { ax } else { ay };
    (lo * 128 - hi * 53).abs() <= half_w * 128
}

/// Outer octagonal apothem radius of the *fleche* envelope at height `z in [866, 1,920]`,
/// used both for exact geometry and analytical `coarse_chunk` preservation (`pad > 0`).
#[inline]
pub const fn fleche_outer_radius(z: i32) -> i32 {
    if z < FLECHE_BASE_Z {
        56
    } else if z < 976 {
        // Sloped lead-clad pedestal tapering `54 -> 44`.
        54 - ((z - FLECHE_BASE_Z) * 10) / 110
    } else if z < 1156 {
        // First open-work octagonal lantern tier (`R = 40`).
        40
    } else if z < 1320 {
        // Second open-work octagonal lantern tier (`R = 28`).
        28
    } else if z < 1844 {
        // Tapered octagonal needle spire (`R = 24 -> 3`).
        3 + ((21 * (1844 - z)) / 524)
    } else if z < 1862 {
        // Finial gothic crown collar (`R = 5 -> 3`).
        5 - ((z - 1844) * 2) / 18
    } else {
        // Cross stem & gilded rooster (`R = 2`).
        2
    }
}

/// Evaluates the radial oak base framing (*souche / tabouret*) inside the crossing roof
/// (`z in [676, 866)`) transferring the *fleche* load to the four crossing piers while
/// keeping the longitudinal catwalk passage (`dy in [8, 36]`, `z in [686, 752)`) unobstructed.
#[inline]
fn crossing_radial_stool_at(dx: i32, dy: i32, z: i32, rows: &Rows) -> Option<MaterialId> {
    if !(WALL_PLATE_Z..FLECHE_BASE_Z).contains(&z) {
        return None;
    }
    let ax = dx.abs();
    let ay = dy.abs();
    if ax > FLECHE_MAX_HALF_EXTENT || ay > FLECHE_MAX_HALF_EXTENT {
        return None;
    }
    // Keep the interior oak crossing stool strictly below the watertight exterior lead roof:
    let z_roof = roof_slope_z(ay).max(transept_slope_z(ax));
    if z >= z_roof - 1 {
        return None;
    }

    // Keep the walkable longitudinal catwalk corridor strictly unobstructed:
    if (dy - CATWALK_DY_CENTER).abs() <= CATWALK_HALF_W + 2
        && (CATWALK_DECK_Z..LOWER_COLLAR_Z).contains(&z)
    {
        return None;
    }

    let od = oct_dist(ax, ay);
    // Above the lower collar beam (`z >= 752`), build the massive radial oak stool & octagonal
    // king-post drum carrying the 96 m spire straight up through the crossing ridge (`z = 866`):
    if z >= LOWER_COLLAR_Z {
        // Central vertical oak king-post spine (`6 x 6` voxels = `30 cm` square):
        if od <= 4 {
            return Some(rows.oak_beam);
        }
        // Eight radial oak raking struts converging from `(r = 76, z = 752)` to `(r = 46, z = 866)`:
        let r_target = 76 - ((z - LOWER_COLLAR_Z) * 30) / (FLECHE_BASE_Z - LOWER_COLLAR_Z);
        if (od - r_target).abs() <= 3 && (ax <= 3 || ay <= 3 || (ax - ay).abs() <= 4) {
            return Some(rows.oak_beam);
        }
        // Horizontal octagonal collar rings at `z = 788`, `824`, and `856`:
        if ((788..794).contains(&z) || (824..830).contains(&z) || (856..864).contains(&z))
            && (od >= r_target - 5 && od <= r_target + 2 || (ax <= 2 || ay <= 2) && od <= r_target)
        {
            return Some(rows.oak_timber);
        }
    }

    // Below `LOWER_COLLAR_Z` (`676..752`): 4 diagonal oak raking legs outside the catwalk
    // transferring weight outward to the crossing corner piers:
    if (ax - ay).abs() <= 4 && (52..=82).contains(&ax) {
        let r_leg = 82 - ((z - WALL_PLATE_Z) * 26) / (LOWER_COLLAR_Z - WALL_PLATE_Z);
        if (ax - r_leg).abs() <= 4 {
            return Some(rows.oak_beam);
        }
    }

    None
}

#[derive(Clone, Copy)]
struct LanternTier {
    z_base: i32,
    z_top: i32,
    radius: i32,
    wall: i32,
}

/// Evaluates one open-work octagonal Gothic lantern tier with pointed lancet openings on all
/// 8 faces, crocketed gables rising above the cornice and 8 slender corner pinnacles.
#[inline]
fn lantern_tier_at(ax: i32, ay: i32, z: i32, tier: LanternTier, rows: &Rows) -> Option<MaterialId> {
    let LanternTier {
        z_base,
        z_top,
        radius,
        wall,
    } = tier;
    let gable_top = z_top + 48;
    let pinnacle_top = z_top + 60;
    if z < z_base || z > pinnacle_top {
        return None;
    }
    let od = oct_dist(ax, ay);

    // Central structural octagonal lead-clad oak core post (`od <= 3`) keeps the vertical
    // spire axis unbroken right through both open-work lantern galleries:
    if z < z_top && od <= 3 {
        return Some(rows.lead_batten);
    }

    // 8 slender corner pinnacles rising along the 8 octagon vertices up to `pinnacle_top`:
    if z >= z_base && z <= pinnacle_top && on_oct_rib(ax, ay, 3) {
        let pin_r = if z <= z_top {
            3
        } else {
            (3 * (pinnacle_top - z) / (pinnacle_top - z_top)).max(1)
        };
        if (od - (radius + 2)).abs() <= pin_r {
            return Some(if z >= z_top {
                rows.lead_crest
            } else {
                rows.lead_batten
            });
        }
    }

    // 8 steep triangular crocketed gables (*gables*) crowning all 8 faces (`z in [z_top - 30, gable_top]`):
    if z >= z_top - 24 && z <= gable_top && od >= radius - 2 && od <= radius + 3 {
        let face_u = if (ax - ay).abs() * 2 < ax.max(ay) {
            // Diagonal face center (`ax == ay`): tangent distance `(ax - ay).abs() * 181 >> 8`
            ((ax - ay).abs() * 181) >> 8
        } else {
            // Cardinal face center (`ax == 0` or `ay == 0`): tangent distance `min(ax, ay)`
            ax.min(ay)
        };
        let half_face = (radius * 53) >> 7; // apothem * tan(22.5 deg)
        let gable_h = gable_top - (z_top - 24);
        let allow_u = (half_face * (gable_top - z)) / gable_h.max(1);
        if face_u <= allow_u + 2 {
            // Pierced trefoil gable tympanum below the crocketed coping (`face_u < allow_u - 4`):
            if z < z_top + 12 && face_u + 4 < allow_u && z > z_top - 12 {
                return None;
            }
            return Some(rows.lead_crest);
        }
    }

    if z >= z_top {
        return None;
    }

    // Solid floor deck and upper cornice ring of the lantern tier:
    if z < z_base + 8 || z >= z_top - 8 {
        if od <= radius + 2 {
            if z_top == 1156 && z == 1155 && (32..=33).contains(&od) && (ax <= 1 || ay <= 1) {
                return Some(rows.facade_flood);
            }
            return Some(if z >= z_top - 5 || od >= radius {
                rows.lead_crest
            } else {
                rows.lead_plate
            });
        }
        return None;
    }

    // Main octagonal lantern ring (`od in [radius - wall, radius]`):
    if od < radius - wall || od > radius {
        return None;
    }

    // Open pointed Gothic lancet arch on each of the 8 faces:
    let face_u = if (ax - ay).abs() * 2 < ax.max(ay) {
        ((ax - ay).abs() * 181) >> 8
    } else {
        ax.min(ay)
    };
    let lancet_half = ((radius * 44) >> 7).max(4);
    if face_u < lancet_half {
        // Pointed Gothic lancet head springing at `z_top - 38` to `z_top - 14`:
        let spring = z_top - 38;
        let crown = z_top - 14;
        let arch_z = crown - (face_u * (crown - spring)) / lancet_half.max(1);
        if z >= z_base + 14 && z < arch_z {
            // Delicate central vertical lead mullion (`face_u == 0`, only on wide lower tier):
            if radius >= 36 && face_u == 0 && z < spring + 8 {
                return Some(rows.lead_batten);
            }
            return None;
        }
        if z >= arch_z && z < arch_z + 4 {
            return Some(rows.lead_crest);
        }
    }

    Some(if on_oct_rib(ax, ay, 3) {
        rows.lead_batten
    } else {
        rows.lead_plate
    })
}

fn fleche_coarse_at(ax: i32, ay: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if z < FLECHE_BASE_Z - pad {
        return None;
    }
    let z_clamped = z.clamp(FLECHE_BASE_Z, FLECHE_TOP_Z);
    let od = oct_dist(ax, ay);
    let r_base = fleche_outer_radius(z_clamped);
    // Ensure thin upper needle & rooster remain at least `pad + 1` voxels wide so every
    // coarse cell along the central spire column `(1416/e, 0/e, cz)` is solid & connected:
    let r_eff = (r_base + pad).max(pad + 1);
    // Also preserve the four diagonal apostle buttress ridges on the pedestal:
    let on_diag_ridge = z_clamped < 968
        && (ax - ay).abs() <= 7 + pad
        && od <= 70 - ((z_clamped - FLECHE_BASE_Z) * 24) / 102 + pad;
    if od <= r_eff || on_diag_ridge {
        return Some(if z_clamped >= 1856 {
            rows.gilt
        } else if z_clamped >= 1838
            || (1148..=1208).contains(&z_clamped)
            || (1312..=1364).contains(&z_clamped)
        {
            rows.lead_crest
        } else if on_oct_rib(ax, ay, 3 + pad) || on_diag_ridge {
            rows.lead_batten
        } else {
            rows.lead_plate
        });
    }
    None
}

/// Evaluates Viollet-le-Duc's 1859 `96.0 m` (`z = 1,920`) crossing *fleche* at `(x, y, z)`,
/// including analytical `coarse_chunk` spire preservation across clip levels `1..3` (`pad > 0`).
pub fn fleche_at(x: i32, y: i32, z: i32, pad: i32, rows: &Rows) -> Option<MaterialId> {
    if z < WALL_PLATE_Z - pad || z > FLECHE_TOP_Z + pad {
        return None;
    }
    let dx = x - CROSSING_MID_X;
    let dy = y;
    let ax = dx.abs();
    let ay = dy.abs();
    if ax > FLECHE_MAX_HALF_EXTENT + pad || ay > FLECHE_MAX_HALF_EXTENT + pad {
        return None;
    }

    // 1. Coarse clip levels `1..3` (`pad = 1, 2, 4`): unbroken analytical tapered octagonal spire
    // from crossing roof (`z = 866`) to gilded rooster apex (`z = 1,920`), guaranteeing zero
    // detached floating mip islands across all clip levels.
    if pad > 0 {
        return fleche_coarse_at(ax, ay, z, pad, rows);
    }

    // 2. Exact `5 cm` crossing radial oak stool (`z in [676, 866)`):
    if z < FLECHE_BASE_Z {
        return crossing_radial_stool_at(dx, dy, z, rows);
    }

    let od = oct_dist(ax, ay);

    // 3. Sloped octagonal lead-clad pedestal & four diagonal apostle ridges (`z in [866, 976)`):
    if z < 976 {
        let r = fleche_outer_radius(z);
        // Four stepped diagonal ridges (NE/NW/SE/SW) supporting the four statue tiers:
        let ridge_reach = 74 - ((z - FLECHE_BASE_Z) * 26) / 110;
        let on_apostle_ridge = (ax - ay).abs() <= 6 && od <= ridge_reach && z < 966;
        if on_apostle_ridge {
            let step_top = (z - FLECHE_BASE_Z) % 24 < 4;
            return Some(if step_top {
                rows.lead_crest
            } else {
                rows.lead_batten
            });
        }
        if od <= r {
            if z == 975 && (43..=44).contains(&od) && (ax <= 1 || ay <= 1) {
                return Some(rows.facade_flood);
            }
            if z >= 968 {
                return Some(rows.lead_crest);
            }
            if od >= r - 2 && (on_oct_rib(ax, ay, 2) || ax <= 1 || ay <= 1) {
                return Some(rows.lead_batten);
            }
            return Some(rows.lead_plate);
        }
        return None;
    }

    // 4. First & second open-work octagonal lantern tiers + crocketed gables & pinnacles:
    if z < 1384 {
        let tier1 = LanternTier {
            z_base: 976,
            z_top: 1156,
            radius: 40,
            wall: 7,
        };
        if let Some(m) = lantern_tier_at(ax, ay, z, tier1, rows) {
            return Some(m);
        }
        let tier2 = LanternTier {
            z_base: 1156,
            z_top: 1320,
            radius: 28,
            wall: 6,
        };
        if let Some(m) = lantern_tier_at(ax, ay, z, tier2, rows) {
            return Some(m);
        }
    }

    // 5. Tapered octagonal crocketed lead needle spire (`z in [1,320, 1,844)`):
    if (1320..1844).contains(&z) {
        let r = fleche_outer_radius(z);
        // Central vertical structural spire core (`od <= 2`) guarantees unbroken column:
        if od <= 2 {
            return Some(rows.lead_batten);
        }
        // Projecting lead crockets (*crochets*) along all 8 corner ribs every `20` voxels (`1.0 m`):
        let h = z - 1320;
        let crocket = if h % 20 < 5 && on_oct_rib(ax, ay, 2) {
            3
        } else {
            0
        };
        if od <= r + crocket {
            // Hollow interior where wide (`r >= 10`), solid octagonal needle near the top:
            if r >= 10 && od < r - 4 {
                return None;
            }
            if crocket > 0 && od > r {
                return Some(rows.lead_crest);
            }
            if on_oct_rib(ax, ay, 2) || h % 40 < 2 {
                return Some(rows.lead_batten);
            }
            return Some(rows.lead_plate);
        }
        return None;
    }

    // 6. Ornate finial gothic crown collar (`z in [1,844, 1,862)`):
    if (1844..1862).contains(&z) {
        let r = fleche_outer_radius(z);
        let flare = if (1848..1855).contains(&z) && (ax <= 1 || ay <= 1 || (ax - ay).abs() <= 1) {
            3
        } else {
            0
        };
        if od <= r + flare {
            return Some(if z >= 1854 {
                rows.gilt
            } else {
                rows.lead_crest
            });
        }
        return None;
    }

    // 7. Gilded cross (`z in [1,862, 1,910]`) & sculpted gilded rooster (*coq dore*, `z in [1,908, 1,920]`):
    if z <= FLECHE_TOP_Z {
        // Cross vertical stem (`ax <= 1 && ay <= 1`) continuous all the way to `z = 1,916`:
        if ax <= 1 && ay <= 1 && z <= 1916 {
            return Some(rows.gilt);
        }
        // Gilded crossbars at `z in [1,880, 1,884]` with flared trefoil arm tips:
        if (1880..=1884).contains(&z) && ((ax <= 9 && ay <= 1) || (ay <= 9 && ax <= 1)) {
            return Some(rows.gilt);
        }
        if (1878..=1886).contains(&z)
            && (((7..=9).contains(&ax) && ay <= 1) || ((7..=9).contains(&ay) && ax <= 1))
        {
            return Some(rows.gilt);
        }
        // Sculpted gilded copper rooster (*coq dore*) perched at `z = 1,908..=1,920` facing East (`+x`):
        if ay <= 1 && z >= 1908 {
            let body = (-3..=2).contains(&dx) && (1910..=1915).contains(&z);
            let neck_head = (0..=4).contains(&dx) && (1915..=1919).contains(&z);
            let comb_apex = (0..=3).contains(&dx) && z == FLECHE_TOP_Z;
            let beak = dx == 5 && (1917..=1918).contains(&z);
            let tail =
                (-6..=-2).contains(&dx) && (1913..=1918).contains(&z) && (z - 1913) >= (-2 - dx);
            if body || neck_head || comb_apex || beak || tail {
                return Some(rows.gilt);
            }
        }
    }

    None
}

/// Builds shared `(Arc<Prefab>, VoxelCoord, Rot)` placements for Viollet-le-Duc's `16`
/// oxidized verdigris-copper *fleche* statues (`12` Apostles + `4` winged Evangelist
/// tetramorphs) stepping down the four diagonal apostle ridges (`NE`, `NW`, `SW`, `SE`)
/// around `(CROSSING_MID_X, 0)` (`Plan 0179 Phase 2`).
pub fn apostle_placements(lib: &PrefabLibrary) -> Vec<(Arc<Prefab>, VoxelCoord, Rot)> {
    let mut out = Vec::with_capacity(16);
    // Four diagonal quadrants `(sx, sy, rot)` around the crossing spire center `(1416, 0)`.
    let quads = [
        (1, 1, Rot::IDENTITY),
        (-1, 1, rot_90()),
        (-1, -1, rot_180()),
        (1, -1, rot_270()),
    ];
    // Three ascending Apostle tiers per diagonal ridge, seated solidly into the lead ridge.
    // On the SE ridge `(sx, sy) = (1, -1)`, the top Apostle (`d = 34, z = 938`, Saint Thomas
    // bearing Viollet-le-Duc's features) turns `180 deg` inward (`rot_90` vs outward `rot_270`)
    // to admire the spire (`Plan 0222 Phase 2`).
    let apostle_steps = [(34, 938), (41, 914), (48, 890)];
    for (sx, sy, rot) in quads {
        for (d, z) in apostle_steps {
            let cx = CROSSING_MID_X + sx * d;
            let cy = sy * d;
            let apostle_rot = if (sx, sy) == (1, -1) && z == 938 {
                rot_90()
            } else {
                rot
            };
            out.push((
                Arc::clone(&lib.apostle),
                VoxelCoord([cx - 8, cy - 8, z]),
                apostle_rot,
            ));
        }
        // Winged Evangelist tetramorph symbol at the foot of each diagonal ridge (`d = 50, z = 866`).
        let ex = CROSSING_MID_X + sx * 50;
        let ey = sy * 50;
        out.push((
            Arc::clone(&lib.evangelist),
            VoxelCoord([ex - 9, ey - 9, 866]),
            rot,
        ));
    }
    out
}
